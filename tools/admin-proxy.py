import http.server
import urllib.error
import urllib.request

# 模拟飞牛统一网关：给发往 18788 的请求注入管理员身份头，
# 供本地验证设置抽屉的管理员接口（仅本机 18789 端口）。


class Proxy(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.handle_req("GET")

    def do_POST(self):
        self.handle_req("POST")

    def handle_req(self, method):
        length = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(length) if length else None
        req = urllib.request.Request(
            "http://127.0.0.1:18788" + self.path, data=body, method=method
        )
        for key, value in self.headers.items():
            if key.lower() in ("host", "content-length"):
                continue
            req.add_header(key, value)
        req.add_header("X-Trim-Isadmin", "true")
        req.add_header("X-Trim-Userid", "1000")
        req.add_header("X-Trim-Username", "LiuLiu")
        try:
            with urllib.request.urlopen(req) as resp:
                data = resp.read()
                self.send_response(resp.status)
                for key, value in resp.headers.items():
                    if key.lower() in ("transfer-encoding", "content-length", "connection"):
                        continue
                    self.send_header(key, value)
                self.end_headers()
                self.wfile.write(data)
        except urllib.error.HTTPError as err:
            data = err.read()
            self.send_response(err.code)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(data)

    def log_message(self, *args):
        pass


http.server.ThreadingHTTPServer(("127.0.0.1", 18789), Proxy).serve_forever()
