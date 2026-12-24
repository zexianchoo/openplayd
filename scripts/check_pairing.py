#!/usr/bin/env python3
"""Pair with openplayd --native using pyatv's client cryptography.

Manual check, never in CI. It runs the receiver, which is advertised on the
chosen interface until the check ends. Prefer a private VM bridge to a LAN.

    pip install pyatv==0.18.0 srptools==0.2.0
    cargo build --release --locked --features discovery,pairing
    python3 scripts/check_pairing.py target/release/openplayd 192.168.64.1:7001

pyatv is independent of the Rust pairing crate, but it is not an Apple sender.
"""
import os
import plistlib
import pty
import queue
import re
import signal
import socket
import sys
import threading
import time

from cryptography.hazmat.primitives.ciphers.aead import ChaCha20Poly1305
from pyatv.auth.hap_srp import SRPAuthHandler
from pyatv.auth.hap_tlv8 import TlvValue as T, read_tlv, write_tlv


class Receiver:
    """The daemon on a pseudo-terminal. PINs stay in memory and are not printed."""

    def __init__(self, binary, bind):
        self.lines, self.latest = queue.Queue(), None
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            os.execv(binary, [binary, "--native", "--bind", bind])
        threading.Thread(target=self.read, daemon=True).start()

    def read(self):
        pending = b""
        while True:
            try:
                data = os.read(self.fd, 4096)
            except OSError:
                return
            if not data:
                return
            *lines, pending = (pending + data).split(b"\n")
            for line in lines:
                pin = re.match(rb"Pairing PIN: (\d+)", line)
                if pin:
                    self.latest = pin[1].decode()
                else:
                    self.lines.put(line.decode(errors="replace").strip())

    def pin(self):
        """The PIN on screen. A wrong guess replaces it before the next attempt."""
        time.sleep(0.5)  # let the reader catch up with the terminal
        if self.latest is None:
            raise RuntimeError("no PIN was shown")
        return self.latest

    def stop(self):
        try:
            os.kill(self.pid, signal.SIGINT)
        except ProcessLookupError:
            pass
        return os.waitstatus_to_exitcode(os.waitpid(self.pid, 0)[1])


class Sender:
    def __init__(self, address):
        self.socket = socket.create_connection(address, 5)
        self.cseq = self.sent = self.received = 0
        self.keys = None

    def request(self, line, body=b"", protocol="RTSP/1.0"):
        self.cseq += 1
        head = f"{line} {protocol}\r\nCSeq: {self.cseq}\r\nX-Apple-HKP: 3\r\n"
        if body:
            head += "Content-Type: application/octet-stream\r\n"
            head += f"Content-Length: {len(body)}\r\n"
        message = (head + "\r\n").encode() + body
        if self.keys:
            size = len(message).to_bytes(2, "little")
            nonce = bytes(4) + self.sent.to_bytes(8, "little")
            cipher = ChaCha20Poly1305(self.keys[0])
            message = size + cipher.encrypt(nonce, message, size)
            self.sent += 1
        self.socket.sendall(message)
        raw = plain = b""
        while True:
            data = self.socket.recv(4096)
            if not data:
                raise ConnectionError("closed without a complete reply")
            raw += data
            if not self.keys:
                plain = raw
            while self.keys and len(raw) >= 2:
                end = int.from_bytes(raw[:2], "little") + 18
                if len(raw) < end:
                    break
                nonce = bytes(4) + self.received.to_bytes(8, "little")
                cipher = ChaCha20Poly1305(self.keys[1])
                plain += cipher.decrypt(nonce, raw[2:end], raw[:2])
                self.received += 1
                raw = raw[end:]
            head, found, rest = plain.partition(b"\r\n\r\n")
            length = re.search(rb"\r\nContent-Length: (\d+)", head)
            if found and length and len(rest) >= int(length[1]):
                return int(head.split(b" ")[1]), rest[: int(length[1])]

    def tlv(self, line, fields):
        status, body = self.request(line, write_tlv(fields))
        if status != 200:
            raise ConnectionError(f"{line} returned {status}")
        return read_tlv(body)

    def pair(self, read_pin):
        """Returns credentials, or None if the receiver refused the PIN."""
        srp = SRPAuthHandler()
        srp.initialize()
        self.request("POST /pair-pin-start")
        reply = self.tlv("POST /pair-setup", {T.Method: b"\0", T.SeqNo: b"\1"})
        srp.step1(read_pin())
        key, proof = srp.step2(bytes(reply[T.PublicKey]), bytes(reply[T.Salt]))
        fields = {T.SeqNo: b"\3", T.PublicKey: key, T.Proof: proof}
        reply = self.tlv("POST /pair-setup", fields)
        if T.Error in reply:
            return None
        # pyatv skips this check. srptools takes the proof as hex.
        if not srp._session.verify_proof(bytes(reply[T.Proof]).hex().encode()):
            raise ConnectionError("the receiver did not prove it knows the PIN")
        fields = {T.SeqNo: b"\5", T.EncryptedData: srp.step3(name="check")}
        reply = self.tlv("POST /pair-setup", fields)
        return srp.step4(bytes(reply[T.EncryptedData]))

    def verify(self, credentials):
        srp = SRPAuthHandler()
        _, key = srp.initialize()
        reply = self.tlv("POST /pair-verify", {T.SeqNo: b"\1", T.PublicKey: key})
        proof = srp.verify1(
            credentials, bytes(reply[T.PublicKey]), bytes(reply[T.EncryptedData])
        )
        fields = {T.SeqNo: b"\3", T.EncryptedData: proof}
        if T.Error in self.tlv("POST /pair-verify", fields):
            return False
        self.keys = srp.verify2(
            "Control-Salt", "Control-Write-Encryption-Key", "Control-Read-Encryption-Key"
        )
        return True


def wrong(pin):
    return ("1" if pin[0] == "0" else "0") + pin[1:]


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    receiver, failed = Receiver(*sys.argv[1:]), []

    def check(name, passed):
        print("PASS" if passed else "FAIL", name)
        if not passed:
            failed.append(name)

    try:
        first = receiver.lines.get(timeout=15)
        listening = re.fullmatch(r"openplayd: RTSP on (.+):(\d+)", first)
        if not listening:
            raise SystemExit(first)
        address = (listening[1].strip("[]"), int(listening[2]))

        sender = Sender(address)
        status, info = sender.request("GET /info")
        flags = plistlib.loads(info)["statusFlags"]
        check("info says a PIN is required", (status, flags) == (200, 0x208))
        credentials = sender.pair(receiver.pin)
        check("pairs with the displayed PIN", credentials is not None)
        check("verifies and encrypts", sender.verify(credentials))
        check("same info when encrypted", sender.request("GET /info") == (200, info))
        check("media is refused", sender.request("SETUP rtsp://x/1")[0] == 501)
        check("reconnect needs a new PIN", not Sender(address).verify(credentials))
        refused = Sender(address).pair(lambda: wrong(receiver.pin())) is None
        check("wrong PIN is refused", refused)
        sender = Sender(address)
        credentials = sender.pair(receiver.pin)
        check("pairs again afterwards", credentials and sender.verify(credentials))
        http = Sender(address).request("GET /info", protocol="HTTP/1.1")
        check("HTTP/1.1 is refused", http[0] == 400)
    finally:
        code = receiver.stop()
    check("stops cleanly while connected", code == 0)
    return bool(failed)


if __name__ == "__main__":
    sys.exit(main())
