#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 The Kyubi contributors
# SPDX-License-Identifier: GPL-3.0-or-later
"""The network-leak harness's https front (docs/testing-and-automation.md, 11).

    leak-tls-front.py --dir <dir> --to <ip:port>

Makes a throwaway CA and a certificate for 127.0.0.1 with `openssl` in
<dir> (ca.pem is the CA the probe trusts through SSL_CERT_FILE), listens
for https on a free port of 127.0.0.1, prints `LISTENING <port>`, and
answers every request with `302 Found` to `http://<to>/downgraded`,
printing `SERVED` after each. crates/kyubi-e2e/tests/leak.rs starts it for
the downgrade run, which a `direct` client must refuse (EG-16). It only
ever listens on loopback, and the keys never leave <dir>.
"""

import argparse
import http.server
import pathlib
import ssl
import subprocess
import sys


def openssl(*args: str) -> None:
    subprocess.run(["openssl", *args], check=True, capture_output=True)


def make_certs(directory: pathlib.Path) -> tuple[pathlib.Path, pathlib.Path]:
    """A CA, and a leaf for IP 127.0.0.1 that it signs, valid for two days."""
    directory.mkdir(parents=True, exist_ok=True)
    ca_key, ca = directory / "ca.key", directory / "ca.pem"
    key, csr, leaf = directory / "leaf.key", directory / "leaf.csr", directory / "leaf.pem"
    ext = directory / "leaf.ext"
    openssl(
        "req", "-x509", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256",
        "-nodes", "-keyout", str(ca_key), "-out", str(ca), "-days", "2",
        "-subj", "/CN=kyubi leak harness CA",
        "-addext", "basicConstraints=critical,CA:TRUE",
        "-addext", "keyUsage=critical,keyCertSign,cRLSign",
    )
    openssl(
        "req", "-new", "-newkey", "ec", "-pkeyopt", "ec_paramgen_curve:P-256",
        "-nodes", "-keyout", str(key), "-out", str(csr), "-subj", "/CN=127.0.0.1",
    )
    ext.write_text(
        "basicConstraints=critical,CA:FALSE\n"
        "keyUsage=critical,digitalSignature\n"
        "extendedKeyUsage=serverAuth\n"
        "subjectAltName=IP:127.0.0.1\n"
    )
    openssl(
        "x509", "-req", "-in", str(csr), "-CA", str(ca), "-CAkey", str(ca_key),
        "-CAcreateserial", "-out", str(leaf), "-days", "2", "-extfile", str(ext),
    )
    return leaf, key


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--dir", required=True, type=pathlib.Path)
    parser.add_argument("--to", required=True, help="the plain listener, ip:port")
    args = parser.parse_args()
    leaf, key = make_certs(args.dir)
    location = f"http://{args.to}/downgraded"

    class Redirect(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def answer(self) -> None:
            length = int(self.headers.get("content-length") or 0)
            if length:
                self.rfile.read(length)
            self.send_response(302)
            self.send_header("location", location)
            self.send_header("content-length", "0")
            self.send_header("connection", "close")
            self.end_headers()
            print("SERVED", flush=True)

        do_GET = do_POST = do_PUT = do_HEAD = do_OPTIONS = answer

        def log_message(self, *_args: object) -> None:
            pass

    context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    context.minimum_version = ssl.TLSVersion.TLSv1_2
    context.load_cert_chain(leaf, key)
    context.set_alpn_protocols(["http/1.1"])
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Redirect)
    server.socket = context.wrap_socket(server.socket, server_side=True)
    print(f"LISTENING {server.server_address[1]}", flush=True)
    server.serve_forever()
    return 0


if __name__ == "__main__":
    sys.exit(main())
