"""Press key combinations in an X11 session through XTEST, as a user would.

  x11_keys.py CTRL+ALT+t [F9 ...]     press and release each combination in turn
  x11_keys.py --hold 2 F9             hold the last key for 2 seconds

Combinations are in the XDG shortcuts format the app's hotkeys use: modifiers
CTRL, ALT, SHIFT and LOGO, then an X keysym name such as `d`, `comma` or `F9`.
Needs only libX11 and libXtst (ctypes), no xdotool or python-xlib. Run with the
host's `python3 -I` while DISPLAY is set.
"""
import ctypes
import sys
import time

MODIFIERS = {"CTRL": "Control_L", "ALT": "Alt_L", "SHIFT": "Shift_L", "LOGO": "Super_L"}
GAP = 0.03

x11 = ctypes.cdll.LoadLibrary("libX11.so.6")
xtst = ctypes.cdll.LoadLibrary("libXtst.so.6")
x11.XOpenDisplay.restype = ctypes.c_void_p
x11.XOpenDisplay.argtypes = [ctypes.c_char_p]
x11.XStringToKeysym.restype = ctypes.c_ulong
x11.XStringToKeysym.argtypes = [ctypes.c_char_p]
x11.XKeysymToKeycode.restype = ctypes.c_ubyte
x11.XKeysymToKeycode.argtypes = [ctypes.c_void_p, ctypes.c_ulong]
x11.XFlush.argtypes = [ctypes.c_void_p]
x11.XCloseDisplay.argtypes = [ctypes.c_void_p]
xtst.XTestFakeKeyEvent.argtypes = [ctypes.c_void_p, ctypes.c_uint, ctypes.c_int, ctypes.c_ulong]


def keycode(display, name):
    keysym = x11.XStringToKeysym(name.encode())
    code = x11.XKeysymToKeycode(display, keysym) if keysym else 0
    if not code:
        sys.exit(f"no key for {name!r} in this keyboard layout")
    return code


def press(display, combination, hold):
    *modifiers, key = combination.split("+")
    codes = [keycode(display, MODIFIERS[m.upper()]) for m in modifiers]
    codes.append(keycode(display, key))
    for index, code in enumerate(codes):
        xtst.XTestFakeKeyEvent(display, code, True, 0)
        x11.XFlush(display)
        time.sleep(hold if index == len(codes) - 1 else GAP)
    for code in reversed(codes):
        xtst.XTestFakeKeyEvent(display, code, False, 0)
        x11.XFlush(display)
        time.sleep(GAP)


def main(args):
    hold = GAP
    if args[:1] == ["--hold"]:
        hold = float(args[1])
        args = args[2:]
    if not args:
        sys.exit(__doc__)
    display = x11.XOpenDisplay(None)
    if not display:
        sys.exit("no X display")
    for combination in args:
        press(display, combination, hold)
        time.sleep(0.2)
    x11.XCloseDisplay(display)


if __name__ == "__main__":
    main(sys.argv[1:])
