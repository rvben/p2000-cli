"""Exercise the Rust CLI entry point over real loopback HTTP with synthetic RSS."""
import gzip
import json
import os
import pty
import select
import subprocess
import sys
import tempfile
import threading
import time
import unittest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

FIXTURE, BINARY = sys.argv[1:]
del sys.argv[1:]
CHANNEL = "<title>Fixture</title><link>https://example.org/</link><description>Training feed</description>"
SUMMER = "Mon, 01 Jun 2026 10:01:00 +0000"
WINTER = "Sun, 01 Feb 2026 10:01:00 +0000"


def rss(*items):
    return ('<rss version="2.0"><channel>' + CHANNEL + "".join(items) + "</channel></rss>").encode()


def item(title, date=SUMMER, extra=""):
    return f"<item><title>{title}</title><pubDate>{date}</pubDate>{extra}</item>"


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        server = self.server
        server.requests.append(self.path)
        server.request_headers.append(self.headers)
        status, headers, body = (server.sequence.pop(0) if server.sequence
                                 else (server.status, server.headers, server.body))
        self.send_response(status)
        for key, value in headers.items():
            self.send_header(key, value)
        self.end_headers()
        time.sleep(server.delay)
        try:
            self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError):
            pass

    def log_message(self, *args):
        pass


class FeedCLI(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
        cls.thread = threading.Thread(target=cls.server.serve_forever, daemon=True)
        cls.thread.start()

    @classmethod
    def tearDownClass(cls):
        cls.server.shutdown()
        cls.thread.join()
        cls.server.server_close()

    def setUp(self):
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        self.config = Path(home.name) / "config/p2000/config.toml"
        self.env = dict(os.environ, HOME=home.name, XDG_CONFIG_HOME=str(self.config.parents[1]),
                        P2000_FIXTURE_PORT=str(self.server.server_port), P2000_FIXTURE_TIMEOUT_MS="3000",
                        NO_PROXY="127.0.0.1", no_proxy="127.0.0.1")
        self.server.status = 200
        self.server.headers = {}
        self.server.body = rss(item("P 1 Oefening"))
        self.server.delay = 0
        self.server.requests = []
        self.server.request_headers = []
        self.server.sequence = []

    def run_cli(self, *args, code=0, binary=FIXTURE):
        result = subprocess.run([binary, *args], env=self.env, capture_output=True, timeout=8)
        self.assertEqual(result.returncode, code, (result.stdout[:400], result.stderr[:800]))
        if code < 2:
            self.assertEqual(result.stderr, b"")
        else:
            self.assertEqual(result.stdout, b"")
        return result

    def error(self, *args, kind, code=2):
        data = json.loads(self.run_cli(*args, code=code).stderr)["error"]
        self.assertEqual((data["kind"], data["exit_code"]), (kind, code))
        return data

    def test_filter_paths_and_nationwide_default(self):
        for args, path in [
            ([], "all.rss"), (["--region", "utrecht"], "region/utrecht.rss"),
            (["latest", "--service", "knrm"], "discipline/knrm.rss"),
            (["--service", "trauma", "--region", "all"], "discipline/trauma.rss"),
            (["latest", "--region", "twente", "--service", "politie"], "region/twente/politie.rss"),
        ]:
            with self.subTest(args=args):
                self.server.requests.clear()
                data = json.loads(self.run_cli(*args).stdout)
                self.assertEqual(self.server.requests, ["/feeds/" + path])
                self.assertEqual(data["source"]["feed_url"], "https://alarmeringen.nl/feeds/" + path)
                self.assertEqual(data["alerts"][0]["title"], "P 1 Oefening")

    def test_config_and_offline_discovery(self):
        self.config.parent.mkdir(parents=True)
        self.config.write_text('region = "utrecht"')
        self.assertEqual(json.loads(self.run_cli().stdout)["region"], "utrecht")
        self.error("--service", "trauma", kind="usage", code=3)
        for invalid in ["region = 0", 'region = "unknown"', 'regio = "all"', ""]:
            self.config.write_text(invalid)
            self.error(kind="config")
        self.assertEqual(json.loads(self.run_cli("--region", "all").stdout)["region"], "all")
        before = list(self.server.requests)
        regions = json.loads(self.run_cli("regions", binary=BINARY).stdout)
        self.assertEqual(len(regions), 25)
        self.assertIn({"slug":"ijsselland","name":"IJsselland"}, regions)
        self.assertEqual(self.server.requests, before)
        self.assertTrue(self.run_cli("completions", "zsh", binary=BINARY).stdout)
        self.assertEqual(self.run_cli("--json","completions","fish",binary=BINARY).stdout,
                         self.run_cli("completions","fish",binary=BINARY).stdout)

    def test_order_limit_null_and_preservation(self):
        self.server.body = rss(item("Old", WINTER), item("A &amp; B", extra="<guid>000123</guid>"), item("Tie"))
        data = json.loads(self.run_cli("latest","--limit","2").stdout)
        self.assertEqual((data["available"],len(data["alerts"])), (3,2))
        first, second = data["alerts"]
        self.assertEqual(first, {"title":"A & B","description":None,"link":None,"guid":"000123","published_at":"2026-06-01T12:01:00+02:00"})
        self.assertEqual(second["title"], "Tie")
        self.assertIsNone(second["guid"])
        self.assertIn(b"2026-02-01 11:01:00 +01:00", self.run_cli("-o","text").stdout)
        self.server.body = rss(*(item(str(i)) for i in range(31)))
        data = json.loads(self.run_cli().stdout)
        self.assertEqual((data["available"],len(data["alerts"])), (31,10))

    def test_real_terminal_and_explicit_formats(self):
        master, slave = pty.openpty()
        try:
            with subprocess.Popen([FIXTURE], stdout=slave, stderr=subprocess.PIPE, env=self.env) as child:
                _, err = child.communicate(timeout=8)
                self.assertEqual((child.returncode,err),(0,b""))
            terminal = os.read(master,8192)
            self.assertIn(b"P 1 Oefening",terminal)
            self.assertIn(b"CC BY-NC-ND",terminal)
            self.assertFalse(terminal.startswith(b"{"))
        finally:
            os.close(master)
            os.close(slave)
        self.assertIn(b"of 1 alerts", self.run_cli("-o", "text","latest").stdout)
        self.assertEqual(json.loads(self.run_cli("latest","--json").stdout)["available"],1)

    def test_item_links_conform_to_the_advertised_uri_format(self):
        for link in ["https://example.org/a%20b", "HTTP://example.org/train?a=1"]:
            self.server.body = rss(item("Oefening", extra=f"<link>{link}</link>"))
            self.assertEqual(json.loads(self.run_cli().stdout)["alerts"][0]["link"], link)
        for raw, expected in [("\n  https://example.org/a  \n", "https://example.org/a"), ("", None), ("   ", None)]:
            with self.subTest(raw=raw):
                self.server.body = rss(item("Oefening", extra=f"<link>{raw}</link>"))
                self.assertEqual(json.loads(self.run_cli().stdout)["alerts"][0]["link"], expected)
        for link in ["https://example.org/bad path", "https:example.org",
                     "https://example.org/%xx", "https:///path", "&#xA0;", "&#x3000;https://example.org/a"]:
            with self.subTest(link=link):
                self.server.body = rss(item("Oefening", extra=f"<link>{link}</link>"))
                self.error(kind="feed")

    def test_empty_vs_invalid_and_unknown(self):
        self.server.body = rss()
        empty = json.loads(self.run_cli(code=1).stdout)
        self.assertEqual((empty["alerts"],empty["available"]),([],0))
        for body in [b"<html>login</html>", b"<rss>", b'<rss version="2.0"><channel/></rss>',
                     rss(item("", WINTER)), rss(item("Bad date","yesterday")), rss(item("Bad space","&#xA0;" + SUMMER)),
                     rss(item("Good"), item("Invalid tail","invalid")),
                     rss(item("Duplicate", extra="<title>extra</title>")),
                     rss(item("Bad link",extra="<link>/relative</link>"))]:
            with self.subTest(body=body):
                self.server.body = body
                self.error("--limit","1",kind="feed")

    def test_status_redirect_timeout_and_byte_cap(self):
        self.server.headers = {"Location": "/elsewhere"}
        for status, kind, retry in [(301,"http",False),(403,"http",False),(429,"upstream_unavailable",True),(503,"upstream_unavailable",True)]:
            self.server.status = status
            self.server.requests.clear()
            self.assertEqual(self.error(kind=kind)["retryable"],retry)
            self.assertEqual(self.server.requests,["/feeds/all.rss"])
        self.server.status = 200
        self.server.headers = {"Content-Encoding":"gzip"}
        self.server.body = gzip.compress(b" "*(2*1024*1024+1))
        self.assertIn("limit", self.error(kind="feed")["message"].lower())
        self.server.headers = {}
        self.env["P2000_FIXTURE_TIMEOUT_MS"] = "100"
        self.server.delay = 0.4
        self.assertTrue(self.error(kind="timeout",code=5)["retryable"])

    def test_watch_baseline_conditionals_dedup_and_count(self):
        old = item("Baseline", extra="<guid>one</guid>")
        changed = item("Edited title", extra="<guid>one</guid>")
        late = item("Late")
        early = item("Early", WINTER, "<link>https://example.org/early</link>")
        other = item("Tie", extra="<guid> </guid>")
        self.server.sequence = [
            (200, {"ETag": '"v1"', "Last-Modified": SUMMER}, rss(old)),
            (304, {"ETag": '"v2"'}, b""),
            (200, {}, rss(changed, late, late, early)),
            (200, {}, rss(changed)),
            (200, {}, rss(changed, late, other, item("Beyond count"))),
        ]
        self.config.parent.mkdir(parents=True)
        self.config.write_text('region = "utrecht"')
        records = [json.loads(line) for line in self.run_cli(
            "watch", "--service", "politie", "--count", "3").stdout.splitlines()]
        self.assertEqual([r["alert"]["title"] for r in records], ["Early", "Late", "Tie"])
        self.assertTrue(all(r["source"]["provider"] == "Alarmeringen.nl" for r in records))
        self.assertEqual(self.server.requests, ["/feeds/region/utrecht/politie.rss"] * 5)
        headers = self.server.request_headers
        self.assertIsNone(headers[0].get("If-None-Match"))
        self.assertEqual(headers[1]["If-None-Match"], '"v1"')
        self.assertEqual(headers[1]["If-Modified-Since"], SUMMER)
        self.assertEqual(headers[2]["If-None-Match"], '"v2"')
        self.assertIsNone(headers[3].get("If-Modified-Since"))
        self.assertIsNone(headers[3].get("If-None-Match"))

    def test_watch_gap_and_failure_after_output(self):
        self.server.sequence = [(200, {}, rss(item("Baseline"))), (200, {}, rss()),
                                (200, {}, rss(item("New"))), (503, {}, b"")]
        result = subprocess.run([FIXTURE, "watch", "--json"], env=self.env,
                                capture_output=True, timeout=8)
        self.assertEqual(result.returncode, 2)
        self.assertEqual(json.loads(result.stdout)["alert"]["title"], "New")
        warning, error = map(json.loads, result.stderr.splitlines())
        self.assertEqual(warning["warning"]["kind"], "possible_gap")
        self.assertTrue(error["error"]["retryable"])
        self.assertEqual(error["error"]["kind"], "upstream_unavailable")

    def test_watch_real_terminal_and_empty_baseline(self):
        self.server.sequence = [(200, {}, rss()), (200, {}, rss(item("First")))]
        master, slave = pty.openpty()
        try:
            result = subprocess.run([FIXTURE, "watch", "--count", "1"], stdout=slave,
                                    stderr=subprocess.PIPE, env=self.env, timeout=8)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn(b"Watching https://alarmeringen.nl/feeds/all.rss", result.stderr)
            self.assertIn(b"CC BY-NC-ND", result.stderr)
            self.assertIn(b"First", os.read(master, 8192))
        finally:
            os.close(master)
            os.close(slave)

    def test_watch_flushes_while_running_and_accepts_closed_pipe(self):
        self.server.sequence = [(200, {}, rss()), (200, {}, rss(item("First")))]
        self.server.body = rss(item("First"))
        child = subprocess.Popen([FIXTURE, "watch"], stdout=subprocess.PIPE,
                                 stderr=subprocess.PIPE, env=self.env)
        try:
            self.assertTrue(select.select([child.stdout], [], [], 4)[0])
            self.assertEqual(json.loads(child.stdout.readline())["alert"]["title"], "First")
            self.assertIsNone(child.poll())
            child.stdout.close()
            self.server.body = rss(item("First"), item("Second"))
            self.assertEqual(child.wait(timeout=4), 0)
            self.assertEqual(child.stderr.read(), b"")
        finally:
            child.kill()
            child.wait()
            child.stdout.close()
            child.stderr.close()

    def test_watch_rejects_unsolicited_304_and_invalid_args(self):
        self.server.status = 304
        self.error("watch", kind="http")
        self.server.requests.clear()
        for args in [("watch","--count","0"), ("watch","--limit","1"),
                     ("watch","--region","utrecht","--service","trauma")]:
            self.error(*args, kind="usage", code=3)
        self.assertEqual(self.server.requests, [])

    def test_usage_errors(self):
        for args in [("--region","absent"),("--limit","0"),("regions","--limit","2"),
                     ("--service","fire"),("--json","-o","json"),("--region","utrecht","regions")]:
            self.error(*args,kind="usage",code=3)
        self.assertTrue(self.run_cli("-o","text","--bad",code=3).stderr.startswith(b"p2000:"))
        self.assertEqual(self.server.requests,[])


if __name__ == "__main__":
    unittest.main()
