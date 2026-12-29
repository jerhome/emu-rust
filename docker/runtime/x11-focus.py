"""Gives the keyboard focus to the emu-rust window on the noVNC virtual screen (started by entrypoint.sh).

Xvfb runs without a window manager, so no window ever gets the X focus and winit then ignores the keys. This keeps
watching, because the window may open late or be created again. Standard library only (libX11 through ctypes).
"""

import ctypes
import sys
import time
from ctypes import POINTER, byref, c_char_p, c_int, c_long, c_uint, c_ulong, c_void_p

IS_VIEWABLE = 2
REVERT_TO_POINTER_ROOT = 1
NO_FOCUS = (0, 1)  # None, PointerRoot


class WindowAttributes(ctypes.Structure):
    _fields_ = [
        ("x", c_int), ("y", c_int), ("width", c_int), ("height", c_int), ("border_width", c_int), ("depth", c_int),
        ("visual", c_void_p), ("root", c_ulong), ("class_", c_int), ("bit_gravity", c_int), ("win_gravity", c_int),
        ("backing_store", c_int), ("backing_planes", c_ulong), ("backing_pixel", c_ulong), ("save_under", c_int),
        ("colormap", c_ulong), ("map_installed", c_int), ("map_state", c_int), ("all_event_masks", c_long),
        ("your_event_mask", c_long), ("do_not_propagate_mask", c_long), ("override_redirect", c_int),
        ("screen", c_void_p),
    ]


x11 = ctypes.CDLL("libX11.so.6")
ERROR_HANDLER = ctypes.CFUNCTYPE(c_int, c_void_p, c_void_p)
for function, result, arguments in (
    ("XOpenDisplay", c_void_p, [c_char_p]),
    ("XDefaultRootWindow", c_ulong, [c_void_p]),
    ("XQueryTree", c_int, [c_void_p, c_ulong, POINTER(c_ulong), POINTER(c_ulong), POINTER(POINTER(c_ulong)),
                           POINTER(c_uint)]),
    ("XFetchName", c_int, [c_void_p, c_ulong, POINTER(c_void_p)]),
    ("XGetWindowAttributes", c_int, [c_void_p, c_ulong, POINTER(WindowAttributes)]),
    ("XGetInputFocus", c_int, [c_void_p, POINTER(c_ulong), POINTER(c_int)]),
    ("XSetInputFocus", c_int, [c_void_p, c_ulong, c_int, c_ulong]),
    ("XSync", c_int, [c_void_p, c_int]),
    ("XFree", c_int, [c_void_p]),
    ("XSetErrorHandler", c_void_p, [ERROR_HANDLER]),
):
    getattr(x11, function).restype = result
    getattr(x11, function).argtypes = arguments


def emu_window(display, root):
    """The visible top-level window titled "emu-rust...", or None."""
    unused_root, parent, children, count = c_ulong(), c_ulong(), POINTER(c_ulong)(), c_uint()
    if not x11.XQueryTree(display, root, byref(unused_root), byref(parent), byref(children), byref(count)):
        return None
    found = None
    for window in children[: count.value]:
        name = c_void_p()
        if not x11.XFetchName(display, window, byref(name)) or not name.value:
            continue
        title = ctypes.string_at(name.value)
        x11.XFree(name)
        attributes = WindowAttributes()
        if (title.startswith(b"emu-rust") and x11.XGetWindowAttributes(display, window, byref(attributes))
                and attributes.map_state == IS_VIEWABLE):
            found = window
            break
    if children:
        x11.XFree(children)
    return found


def main():
    display = x11.XOpenDisplay(None)
    if not display:
        sys.exit("x11-focus: cannot open the display, the keyboard will not work")
    # A window can vanish between two calls (BadWindow, BadMatch): the default handler would end the process.
    ignore = ERROR_HANDLER(lambda _display, _event: 0)
    x11.XSetErrorHandler(ignore)
    root = x11.XDefaultRootWindow(display)
    focused, revert = c_ulong(), c_int()
    while True:
        x11.XGetInputFocus(display, byref(focused), byref(revert))
        # A window that has the focus keeps it: only give it when nobody has it (start, window gone).
        if focused.value in NO_FOCUS:
            window = emu_window(display, root)
            if window:
                x11.XSetInputFocus(display, window, REVERT_TO_POINTER_ROOT, 0)  # 0: CurrentTime
                x11.XSync(display, 0)
        time.sleep(0.3)


main()
