"""The X11 clipboard from outside: who owns it, what it holds, and an image
held the way GTK 3 apps such as gnome-screenshot hold one.

Run with the host's python3 (GTK 3 and python-xlib) in an X11 session:

    python3 -I x11_clipboard.py targets          # owner, each target's size, INCR or not
    python3 -I x11_clipboard.py own-image a.png  # hold an image until another app copies
    python3 -I x11_clipboard.py manager          # who owns CLIPBOARD_MANAGER
"""
import sys
import time

from Xlib import X, display

TIMEOUT = 5.0


def window_name(d, window):
    """The WM_CLASS or name of `window` or of the top-level window it belongs to."""
    try:
        w = d.create_resource_object("window", window)
        for _ in range(8):
            cls = w.get_wm_class()
            if cls:
                return cls[1]
            name = w.get_wm_name()
            if name:
                return name
            w = w.query_tree().parent
            if not w or w.id == d.screen().root.id:
                break
    except Exception:  # noqa: BLE001 - the window may be gone
        pass
    return "?"


def owner_of(d, selection):
    owner = d.get_selection_owner(d.intern_atom(selection))
    if owner == X.NONE:
        return None
    return owner.id if hasattr(owner, "id") else owner


def wait(d, test):
    end = time.monotonic() + TIMEOUT
    while time.monotonic() < end:
        while d.pending_events():
            ev = d.next_event()
            if test(ev):
                return ev
        time.sleep(0.005)
    return None


def convert(d, window, target, prop):
    """Reads `target` of CLIPBOARD into `prop`: (bytes, type name, by INCR) or None."""
    clipboard = d.intern_atom("CLIPBOARD")
    incr = d.intern_atom("INCR")
    window.delete_property(prop)
    window.convert_selection(clipboard, target, prop, X.CurrentTime)
    d.flush()
    ev = wait(
        d,
        lambda e: e.type == X.SelectionNotify and e.target == target,
    )
    if ev is None or ev.property == X.NONE:
        return None
    reply = window.get_full_property(prop, X.AnyPropertyType)
    window.delete_property(prop)
    d.flush()
    if reply is None:
        return None
    if reply.property_type != incr:
        return bytes_of(reply), d.get_atom_name(reply.property_type), False
    data = b""
    kind = None
    while True:
        ev = wait(
            d,
            lambda e: e.type == X.PropertyNotify
            and e.atom == prop
            and e.state == X.PropertyNewValue,
        )
        if ev is None:
            return None
        piece = window.get_full_property(prop, X.AnyPropertyType)
        window.delete_property(prop)
        d.flush()
        if piece is None:
            return None
        kind = kind or d.get_atom_name(piece.property_type)
        chunk = bytes_of(piece)
        if not chunk:
            return data, kind, True
        data += chunk


def bytes_of(reply):
    value = reply.value
    if isinstance(value, (bytes, bytearray)):
        return bytes(value)
    if isinstance(value, str):
        return value.encode("latin-1")
    width = reply.format // 8
    return b"".join(int(v).to_bytes(width, sys.byteorder) for v in value)


def targets():
    d = display.Display()
    owner = owner_of(d, "CLIPBOARD")
    if owner is None:
        print("CLIPBOARD has no owner")
        return
    print(f"owner {owner:#x} ({window_name(d, owner)})")
    window = d.screen().root.create_window(0, 0, 1, 1, 0, X.CopyFromParent)
    window.change_attributes(event_mask=X.PropertyChangeMask)
    prop = d.intern_atom("X11_CLIPBOARD_PROBE")
    listed = convert(d, window, d.intern_atom("TARGETS"), prop)
    if listed is None:
        print("TARGETS refused")
        return
    raw = listed[0]
    atoms = [int.from_bytes(raw[i : i + 4], sys.byteorder) for i in range(0, len(raw), 4)]
    skip = {"TARGETS", "MULTIPLE", "DELETE", "INSERT_SELECTION", "INSERT_PROPERTY", "SAVE_TARGETS"}
    for atom in atoms:
        name = d.get_atom_name(atom)
        if name in skip:
            print(f"  {name}")
            continue
        started = time.monotonic()
        got = convert(d, window, atom, prop)
        took = (time.monotonic() - started) * 1000
        if got is None:
            print(f"  {name}: refused or no answer")
        else:
            data, kind, by_incr = got
            print(
                f"  {name}: {len(data)} bytes, type {kind}"
                f"{', INCR' if by_incr else ''}, {took:.0f} ms"
            )
    window.destroy()
    d.flush()


def manager():
    d = display.Display()
    owner = owner_of(d, "CLIPBOARD_MANAGER")
    if owner is None:
        print("CLIPBOARD_MANAGER has no owner")
    else:
        print(f"CLIPBOARD_MANAGER {owner:#x} ({window_name(d, owner)})")


def own_image(path):
    import gi

    gi.require_version("Gtk", "3.0")
    gi.require_version("Gdk", "3.0")
    from gi.repository import Gdk, GdkPixbuf, GLib, Gtk

    pixbuf = GdkPixbuf.Pixbuf.new_from_file(path)
    clipboard = Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD)
    loop = GLib.MainLoop()
    ours = []

    def changed(_clipboard, event):
        # The first change is this script's own; the next one another app's.
        if not ours:
            ours.append(event.owner)
        elif event.owner != ours[0]:
            loop.quit()

    clipboard.connect("owner-change", changed)
    clipboard.set_image(pixbuf)
    print(f"holding {path} ({pixbuf.get_width()}x{pixbuf.get_height()}) until another app copies")
    try:
        loop.run()
    except KeyboardInterrupt:
        pass


def main():
    command = sys.argv[1] if len(sys.argv) > 1 else "targets"
    if command == "targets":
        targets()
    elif command == "manager":
        manager()
    elif command == "own-image" and len(sys.argv) > 2:
        own_image(sys.argv[2])
    else:
        print(__doc__)
        sys.exit(2)


if __name__ == "__main__":
    main()
