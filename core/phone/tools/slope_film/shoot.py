"""Снять кадры: страницу рисует Chrome или Edge без окна, кадры она присылает сюда же."""
import http.server
import shutil
import socketserver
import subprocess
import sys
import tempfile
import threading
import time
from pathlib import Path
from typing import List, Sequence

#: Столько секунд тишины - и окно считается зависшим: закрываем и доснимаем, чего не хватает.
QUIET_S = 25.0
BROWSERS = (
    r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe", r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    r"C:\Program Files\Google\Chrome\Application\chrome.exe", "google-chrome", "chromium", "chromium-browser", "microsoft-edge",
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
)


def browser() -> str:
    for name in BROWSERS:
        found = name if Path(name).exists() else shutil.which(name)
        if found:
            return found
    raise SystemExit("нужен Chrome или Edge: кадры рисует он")


class Handler(http.server.SimpleHTTPRequestHandler):
    """Отдаёт страницу и складывает присланные кадры."""

    web, frames, log, last = Path(), Path(), [], 0.0

    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=str(self.web), **kwargs)

    def do_POST(self) -> None:
        body = self.rfile.read(int(self.headers["Content-Length"]))
        type(self).last = time.time()
        if self.path.startswith("/frame/"):
            target = self.frames / f"{int(self.path.rsplit('/', 1)[-1]):05d}.jpg"
            half = target.with_suffix(".part")
            half.write_bytes(body)
            half.replace(target)
        else:
            self.log.append(body.decode("utf-8", "replace"))
        self.send_response(204)
        self.end_headers()

    def end_headers(self) -> None:
        self.send_header("Cache-Control", "no-store")
        super().end_headers()

    def log_message(self, *args) -> None:
        pass


class Server(socketserver.ThreadingTCPServer):
    request_queue_size = 128
    daemon_threads = True


def close(opened: subprocess.Popen, profile: str) -> None:
    """Закрыть браузер со всеми его процессами. На Windows они отвязываются от того, кто их открыл: узнаём по папке профиля."""
    if sys.platform == "win32":
        ask = f"Get-CimInstance Win32_Process | Where-Object {{ $_.CommandLine -like '*{Path(profile).name}*' -and $_.Name -match 'edge|chrome' }}"
        subprocess.run(["powershell", "-NoProfile", "-Command", ask + " | ForEach-Object { Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue }"], capture_output=True)
    opened.kill()
    opened.wait(20)
    shutil.rmtree(profile, ignore_errors=True)


def window(work: Path, query: str, seconds: float) -> List[str]:
    """Одно окно: открыть, дождаться кадров, закрыть. Возвращает, что сказала страница."""
    (work / "frames").mkdir(exist_ok=True)
    own = type("Own", (Handler,), {"web": work / "web", "frames": work / "frames", "log": [], "last": time.time()})
    server = Server(("127.0.0.1", 0), own)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    profile = tempfile.mkdtemp(prefix="slope_film_window_")
    opened = subprocess.Popen(
        [browser(), "--headless=new", f"--user-data-dir={profile}", "--enable-gpu", "--ignore-gpu-blocklist", "--force_high_performance_gpu", "--no-first-run",
         "--disable-background-timer-throttling", "--disable-renderer-backgrounding", f"http://127.0.0.1:{server.server_address[1]}/film.html?{query}"],
        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    finish = time.time() + seconds
    try:
        while time.time() < finish and time.time() - own.last < QUIET_S:
            if any(line.startswith(("ГОТОВО", "ОШИБКА")) for line in list(own.log)):
                break
            time.sleep(0.2)
        else:
            own.log.append("ТИШИНА")
    finally:
        close(opened, profile)
        server.shutdown()
        server.server_close()
    return list(own.log)


def film(work: Path, total: int, windows: int = 2, piece: int = 90) -> None:
    """Все кадры, несколькими окнами."""
    lock, busy, failed = threading.Lock(), set(), []

    def take() -> Sequence[int]:
        with lock:
            lost = [number for number in range(total) if number not in busy and not (work / "frames" / f"{number:05d}.jpg").exists()]
            chosen = [number for number in lost if number < lost[0] + piece] if lost and len(failed) < 6 else []
            busy.update(chosen)
            return chosen

    def go() -> None:
        while chosen := take():
            said = window(work, f"wide=1080&scale=1.25&from={chosen[0]}&to={chosen[-1] + 1}", 90 + len(chosen) * 4)
            with lock:
                busy.difference_update(chosen)
                ready = sum(1 for _ in (work / "frames").glob("*.jpg"))
                if not any(line.startswith("ГОТОВО") for line in said):
                    failed.append(said[-1] if said else "ТИШИНА")
                print(f"\rкадров {ready} из {total}", end="", flush=True)

    (work / "frames").mkdir(exist_ok=True)
    threads = [threading.Thread(target=go) for _ in range(windows)]
    for thread in threads:
        thread.start()
    for thread in threads:
        thread.join()
    print()
    if any(not (work / "frames" / f"{number:05d}.jpg").exists() for number in range(total)):
        raise SystemExit(f"браузер не снял все кадры: {failed[-1] if failed else 'без причины'}")
