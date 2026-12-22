# Reads a window through AT-SPI (what screen readers use) for pc_linux.rs, which runs this file with
# python3 -c. Prints one JSON object.
#   tree PID TITLE     the window's buttons, fields and text, in reading order
#   focus PID          the focused element
#   at PID X Y         the smallest named control at a screen position
import json
import sys
import time

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi, Gio, GLib  # noqa: E402

ROLES = {
    "push button": "button", "button": "button", "toggle button": "button", "push button menu": "button",
    "check box": "checkbox", "switch": "checkbox", "radio button": "option", "combo box": "dropdown",
    "entry": "field", "password text": "field", "text": "field", "editbar": "field", "spin button": "number",
    "link": "link", "list item": "item", "table cell": "item", "tree table cell": "item", "icon": "item",
    "menu item": "menu", "check menu item": "menu", "radio menu item": "menu", "menu": "menu",
    "page tab": "tab", "tree item": "tree item", "slider": "slider",
}
TEXTS = {"label", "static", "heading", "paragraph", "text", "alert", "notification", "status bar", "description value", "caption"}
S = Atspi.StateType
END = time.monotonic() + 9


def enable():
    """Ask apps to publish their windows (Qt reacts at once, Firefox when it starts)."""
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)
    bus.call_sync("org.a11y.Bus", "/org/a11y/bus", "org.freedesktop.DBus.Properties", "Set",
                  GLib.Variant("(ssv)", ("org.a11y.Status", "IsEnabled", GLib.Variant("b", True))), None, 0, 3000)


def apps(pid):
    desk = Atspi.get_desktop(0)
    for i in range(desk.get_child_count()):
        try:
            a = desk.get_child_at_index(i)
            if a and a.get_process_id() == pid:
                yield a
        except GLib.Error:
            pass


def kids(node):
    try:
        for i in range(min(node.get_child_count(), 400)):
            try:
                c = node.get_child_at_index(i)
            except GLib.Error:
                continue
            if c:
                yield c
    except GLib.Error:
        return


def windows(pid, title):
    """The window with this title first, then the app's open menus and pop-ups."""
    tops = []
    for a in apps(pid):
        for w in kids(a):
            try:
                st = w.get_state_set()
                if st.contains(S.SHOWING) or st.contains(S.VISIBLE):
                    tops.append((w, w.get_name() or "", w.get_role_name(), st.contains(S.ACTIVE)))
            except GLib.Error:
                pass
    main = [t for t in tops if t[1] and t[1] == title] or [t for t in tops if t[3]] or [t for t in tops if t[1] and (t[1] in title or title in t[1])]
    main = main[:1] or tops[:1]
    pops = [t for t in tops if t not in main and t[2] in ("window", "popup menu", "menu", "tool tip", "list box")]
    return [t[0] for t in main + pops]


def text_of(node, limit):
    try:
        t = node.get_text_iface()
        if not t:
            return ""
        return Atspi.Text.get_text(t, 0, min(limit, Atspi.Text.get_character_count(t))).replace("\ufffc", " ")
    except GLib.Error:
        return ""


def describe(node):
    """(entry or None, look inside?)"""
    st = node.get_state_set()
    role = node.get_role_name()
    if not st.contains(S.SHOWING) and role not in ("application", "filler", "panel"):
        return None, False
    name = " ".join((node.get_name() or "").split())
    box = None
    comp = node.get_component_iface()
    if comp:
        e = comp.get_extents(Atspi.CoordType.SCREEN)
        box = [e.x, e.y, e.width, e.height]
    if not box or box[2] < 2 or box[3] < 2:
        return None, True
    editable = st.contains(S.EDITABLE)
    kind = ROLES.get(role)
    if role in ("text", "entry", "editbar") and not editable:
        kind = None
    if role not in ROLES and editable and st.contains(S.FOCUSABLE) and not role.startswith("document"):
        kind = "field"
    if kind:
        d = {"kind": "text area" if kind == "field" and st.contains(S.MULTI_LINE) else kind, "box": box}
        d["password"] = role == "password text"
        if not name:
            name = " ".join((node.get_description() or "").split())
        if kind in ("field", "dropdown", "number") and not d["password"]:
            d["value"] = " ".join(text_of(node, 1200).split())
        if not name and kind in ("item", "link", "button"):
            name = " ".join(text_of(node, 90).split())
        d["name"] = name
        d["on"] = st.contains(S.CHECKED) or st.contains(S.PRESSED)
        d["selected"] = st.contains(S.SELECTED)
        d["enabled"] = st.contains(S.ENABLED) or st.contains(S.SENSITIVE)
        return d, kind not in ("button", "checkbox", "option", "field", "slider")
    if role in TEXTS:
        t = name or " ".join(text_of(node, 200).split())
        if t:
            return {"kind": "text", "name": t, "box": box}, True  # a label can hold its field, a paragraph its links
    return None, True


def walk(roots, limit):
    out, stack, seen = [], list(reversed(roots)), 0
    while stack and seen < limit and time.monotonic() < END:
        node = stack.pop()
        seen += 1
        try:
            d, inside = describe(node)
        except GLib.Error:
            continue
        if d:
            out.append(d)
        if inside:
            stack.extend(reversed(list(kids(node))))
    return out, seen


def focused(roots):
    stack, seen = list(reversed(roots)), 0
    best = None
    while stack and seen < 4000 and time.monotonic() < END:
        node = stack.pop()
        seen += 1
        try:
            st = node.get_state_set()
            if st.contains(S.FOCUSED):
                d, _ = describe(node)
                best = d or {"kind": node.get_role_name(), "name": node.get_name() or "", "password": node.get_role_name() == "password text"}
            if st.contains(S.SHOWING) or node.get_role_name() == "application":
                stack.extend(reversed(list(kids(node))))
        except GLib.Error:
            continue
    return best, seen


def main():
    cmd, pid = sys.argv[1], int(sys.argv[2])
    Atspi.set_timeout(1500, 3000)
    enable()
    if cmd == "tree":
        out, seen = walk(windows(pid, sys.argv[3]), 5000)
        return {"nodes": seen, "elements": out}
    if cmd == "focus":
        d, seen = focused(list(apps(pid)))
        return {"nodes": seen, "element": d}
    x, y = int(sys.argv[4]), int(sys.argv[5])
    out, seen = walk(windows(pid, sys.argv[3]), 5000)
    hit = [d for d in out if d["box"][0] <= x < d["box"][0] + d["box"][2] and d["box"][1] <= y < d["box"][1] + d["box"][3]]
    hit.sort(key=lambda d: (d["kind"] == "text", d["box"][2] * d["box"][3]))
    return {"nodes": seen, "element": hit[0] if hit else None}


try:
    print(json.dumps(main()))
except Exception as e:  # noqa: BLE001
    print(json.dumps({"error": str(e)}))
