"""Minimal RFB (VNC) client for scripts/test-docker-novnc.sh: keys take the same path as a noVNC user's.

Runs inside the container, against x11vnc on localhost:5900 (no password). Standard library only.

  key KEYSYM   press and release one key
  search       in the library, type "/zzz" and require the search field (top left corner) to change. Only that
               corner is compared: messages elsewhere on the screen come and go by themselves.
"""

import socket
import struct
import sys
import time


class Rfb:
    def __init__(self, deadline=10.0):
        end = time.monotonic() + deadline
        while True:
            try:
                self.sock = socket.create_connection(("127.0.0.1", 5900), timeout=20)
                break
            except OSError:
                if time.monotonic() > end:
                    raise
                time.sleep(0.2)
        self._read(12)
        self.sock.sendall(b"RFB 003.008\n")
        types = self._read(self._read(1)[0])
        if 1 not in types:
            raise OSError("VNC server asks for a password")
        self.sock.sendall(b"\x01")
        if struct.unpack(">I", self._read(4))[0] != 0:
            raise OSError("VNC handshake refused")
        self.sock.sendall(b"\x01")  # shared
        self.width, self.height, pixel_format, name_length = struct.unpack(">HH16sI", self._read(24))
        self._read(name_length)
        self.bytes_per_pixel = pixel_format[0] // 8
        self.sock.sendall(struct.pack(">BxHi", 2, 1, 0))  # SetEncodings: raw only

    def _read(self, size):
        data = bytearray()
        while len(data) < size:
            chunk = self.sock.recv(size - len(data))
            if not chunk:
                raise OSError("VNC connection closed")
            data += chunk
        return bytes(data)

    def screen(self):
        """The whole screen, raw pixels."""
        stride = self.width * self.bytes_per_pixel
        pixels = bytearray(stride * self.height)
        self.sock.sendall(struct.pack(">BBHHHH", 3, 0, 0, 0, self.width, self.height))
        while True:
            message = self._read(1)[0]
            if message == 0:  # FramebufferUpdate
                _, count = struct.unpack(">BH", self._read(3))
                for _ in range(count):
                    x, y, width, height, encoding = struct.unpack(">HHHHi", self._read(12))
                    if encoding != 0:
                        raise OSError("unexpected VNC encoding %d" % encoding)
                    row = width * self.bytes_per_pixel
                    data = self._read(row * height)
                    for line in range(height):
                        start = (y + line) * stride + x * self.bytes_per_pixel
                        pixels[start:start + row] = data[line * row:(line + 1) * row]
                return bytes(pixels)
            if message == 2:  # Bell
                continue
            if message == 3:  # ServerCutText
                self._read(struct.unpack(">3xI", self._read(7))[0])
                continue
            raise OSError("unexpected VNC message %d" % message)

    def key(self, keysym):
        for down in (1, 0):
            self.sock.sendall(struct.pack(">BBxxI", 4, down, keysym))
            time.sleep(0.1)


def search_field(rfb):
    """The top left corner of the library, where the search field is."""
    stride = rfb.width * rfb.bytes_per_pixel
    pixels = rfb.screen()
    return b"".join(pixels[y * stride:y * stride + 200 * rfb.bytes_per_pixel] for y in range(34))


def stable_search_field(rfb, deadline=30.0):
    """Waits for a drawn corner (not one single colour) that stays the same for one second."""
    end = time.monotonic() + deadline
    previous, same = None, 0
    while time.monotonic() < end:
        current = search_field(rfb)
        drawn = current != current[: rfb.bytes_per_pixel] * (len(current) // rfb.bytes_per_pixel)
        same = same + 1 if drawn and current == previous else 0
        if same >= 3:
            return current
        previous = current
        time.sleep(0.4)
    raise OSError("the library never showed up")


def main():
    rfb = Rfb()
    if sys.argv[1] == "key":
        rfb.key(int(sys.argv[2], 0))
        rfb.screen()  # round trip: the server has read the events before we hang up
        return
    before = stable_search_field(rfb)
    for character in "/zzz":
        rfb.key(ord(character))
    end = time.monotonic() + 10
    while time.monotonic() < end:
        if search_field(rfb) != before:
            return
        time.sleep(0.3)
    sys.exit("typing in the library changed nothing in the search field (the keyboard does not reach emu-rust)")


main()
