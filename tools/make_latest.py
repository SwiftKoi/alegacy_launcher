#!/usr/bin/env python3
"""Собирает latest.json для автообновления из установщиков и их подписей.

make_latest.py <папка с файлами> <версия> <адрес папки на сайте>
"""
import datetime
import json
import pathlib
import sys
import urllib.parse

PLATFORMS = {"linux-x86_64": "*.AppImage", "windows-x86_64": "*-setup.exe"}


def main():
    folder, version, base_url = pathlib.Path(sys.argv[1]), sys.argv[2], sys.argv[3].rstrip("/")
    platforms = {}
    for platform, pattern in PLATFORMS.items():
        files = [f for f in folder.rglob(pattern) if f"_{version}_" in f.name]
        if len(files) != 1:
            sys.exit(f"{platform}: нужен один файл версии {version}, найдено {len(files)}")
        installer = files[0]
        signature = installer.with_name(installer.name + ".sig")
        platforms[platform] = {
            "signature": signature.read_text().strip(),
            "url": f"{base_url}/{urllib.parse.quote(installer.name)}",
        }
    latest = {
        "version": version,
        "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": platforms,
    }
    (folder / "latest.json").write_text(json.dumps(latest, indent=2) + "\n")


if __name__ == "__main__":
    main()
