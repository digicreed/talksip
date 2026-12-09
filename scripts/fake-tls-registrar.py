"""Fake SIP registrar over TLS, for checking Talk SIP's TLS transport locally.

Accepts every REGISTER with 200 OK, using a throwaway self-signed certificate
generated with the `openssl` command. Usage:

    python scripts/fake-tls-registrar.py 5061
    # in another shell, from src-tauri/:
    TALKSIP_TEST_TLS_PORT=5061 cargo test
"""

import socket
import ssl
import subprocess
import sys
import tempfile
from pathlib import Path


def respond(request: str) -> str:
    headers = {}
    for line in request.split("\r\n")[1:]:
        name, _, value = line.partition(":")
        headers.setdefault(name.strip().lower(), line)
    lines = ["SIP/2.0 200 OK"]
    lines += [headers[name] for name in ("via", "from", "call-id", "cseq")]
    lines.append(headers["to"] + ";tag=registrar")
    lines += [headers[name] for name in ("contact", "expires") if name in headers]
    lines.append("Content-Length: 0")
    return "\r\n".join(lines) + "\r\n\r\n"


def main() -> None:
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 5061
    with tempfile.TemporaryDirectory() as tmp:
        cert, key = Path(tmp, "cert.pem"), Path(tmp, "key.pem")
        subprocess.run(
            ["openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "1",
             "-subj", "/CN=127.0.0.1", "-keyout", str(key), "-out", str(cert)],
            check=True, capture_output=True,
        )
        context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        context.load_cert_chain(cert, key)

        with socket.create_server(("127.0.0.1", port)) as server:
            print(f"fake TLS registrar listening on 127.0.0.1:{port}", flush=True)
            while True:
                raw, _ = server.accept()
                try:
                    with context.wrap_socket(raw, server_side=True) as conn:
                        buffer = b""
                        while chunk := conn.recv(4096):
                            buffer += chunk
                            while b"\r\n\r\n" in buffer:
                                message, buffer = buffer.split(b"\r\n\r\n", 1)
                                text = message.decode(errors="replace").lstrip()
                                if text.startswith("REGISTER "):
                                    print(text.split("\r\n")[0], flush=True)
                                    conn.sendall(respond(text).encode())
                except (ssl.SSLError, OSError) as error:
                    print(f"connection ended: {error}", flush=True)


if __name__ == "__main__":
    main()
