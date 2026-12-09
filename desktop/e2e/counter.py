"""Counts requests for the sandbox test: HTTP on argv[1] (prints the path),
raw TCP connections on every further port (an https:// request opens one
even though no TLS answer comes). One line per request."""
import http.server
import socket
import sys
import threading


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        print(f"HTTP {self.path}", flush=True)
        self.send_response(200)
        self.send_header("Content-Type", "image/gif")
        self.end_headers()
        self.wfile.write(b"GIF89a\x01\x00\x01\x00\x00\x00\x00;")

    do_POST = do_GET

    def log_message(self, *args):
        pass


def count_connections(port):
    server = socket.socket()
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", port))
    server.listen()
    while True:
        connection, _ = server.accept()
        print(f"TCP {port}", flush=True)
        connection.close()


for extra in sys.argv[2:]:
    threading.Thread(target=count_connections, args=(int(extra),), daemon=True).start()
http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), Handler).serve_forever()
