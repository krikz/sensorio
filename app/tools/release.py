"""Новая версия приложения - сразу в выпуски: установленное само её увидит и предложит поставить. Запускает CI, app.yml, после вливания в main.

    GITHUB_RUN_NUMBER=60 GITHUB_SHA=... NEWS="Что нового (#30)" python app/tools/release.py sensorio.apk

К APK кладёт письмо ``sensorio.json``, его читает ``Updater.kt``: ``{"code": 60, "name": "0.8.60", "news": "Что нового", "apk": "https://..."}``.
Новость - первая строка вливания, её прочтёт человек. Поменялись одни проверки и документы - выпускать нечего.
"""
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
REPO = "krikz/sensorio"
#: От чего меняется само приложение.
SOURCES = ("app/src/main", "app/build.gradle.kts", "app/native.sh", "core/motion/src", "core/phone/src", "core/phone/Cargo.toml", "core/Cargo.toml")


def run(*words: str) -> str:
    return subprocess.run(words, check=True, stdout=subprocess.PIPE, encoding="utf-8", cwd=ROOT).stdout


def last_release() -> tuple:
    """Номер и коммит последнего выпуска приложения; выпусков ещё не было - ноль."""
    best = (0, "")
    for one in json.loads(run("gh", "api", f"repos/{REPO}/releases?per_page=100")):
        found = re.fullmatch(r"app-v\d+\.\d+\.(\d+)", one["tag_name"])
        if found and int(found[1]) > best[0]:
            best = (int(found[1]), one["tag_name"])
    return best


def letter(version: str, code: int, news: str) -> dict:
    """Письмо установленному приложению."""
    title = re.sub(r"\s*\(#\d+\)$", "", news.strip().splitlines()[0]).rstrip(".")
    return {
        "code": code,
        "name": version,
        "news": f"{title}.",
        "apk": f"https://github.com/{REPO}/releases/download/app-v{version}/sensorio.apk",
    }


def main() -> int:
    sys.stdout.reconfigure(encoding="utf-8")
    apk, code, commit = Path(sys.argv[1]).resolve(), int(os.environ["GITHUB_RUN_NUMBER"]), os.environ["GITHUB_SHA"]
    gradle = (ROOT / "app/build.gradle.kts").read_text(encoding="utf-8")
    version = re.search(r'versionName = "([\d.]+)\.\$versionCode"', gradle)[1] + f".{code}"
    last, tag = last_release()
    if tag:
        run("git", "fetch", "--depth=1", "origin", f"refs/tags/{tag}:refs/tags/{tag}")
        if not run("git", "diff", "--name-only", tag, commit, "--", *SOURCES).strip():
            print(f"с выпуска {tag} само приложение не менялось: выпускать нечего")
            return 0
    news = os.environ["NEWS"]
    told = letter(version, code, news)
    (ROOT / "sensorio.json").write_text(json.dumps(told, ensure_ascii=False, indent=1) + "\n", encoding="utf-8")
    notes = "\n".join(news.strip().splitlines()[1:]).strip() + "\n\nСтавится поверх прежней версии; уже стоит 0.8 или новее - предложит сама.\n"
    run(
        "gh", "release", "create", f"app-v{version}", str(apk), "sensorio.json", "-R", REPO, "--target", commit,
        "--title", f"Приложение {version}: {told['news'].rstrip('.')}", "--notes", notes, f"--latest={str(code > last).lower()}",
    )
    print(f"выпущено: {told}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
