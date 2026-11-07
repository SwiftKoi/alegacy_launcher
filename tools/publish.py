#!/usr/bin/env python3
"""Выкладывает установщики на сайт, сверяет их и только потом заменяет latest.json.

Игроки получают обновление в момент замены latest.json, поэтому он идёт последним.

publish.py <папка с файлами и latest.json> <куда для rsync>
"""
import hashlib
import json
import pathlib
import subprocess
import sys
import time
import urllib.parse
import urllib.request


def rsync(files, target):
    subprocess.run(["rsync", "-t", *map(str, files), target], check=True)


def download(url):
    # Адрес каждый раз новый, чтобы не получить копию из кеша по дороге.
    request = urllib.request.Request(f"{url}?t={time.time_ns()}", headers={"User-Agent": "alegacy-publish"})
    with urllib.request.urlopen(request, timeout=300) as response:
        return response.read()


def main():
    folder, target = pathlib.Path(sys.argv[1]), sys.argv[2]
    latest_path = next(folder.rglob("latest.json"))
    latest = json.loads(latest_path.read_text())

    installers = {}
    for platform in latest["platforms"].values():
        name = urllib.parse.unquote(platform["url"].rsplit("/", 1)[1])
        found = list(folder.rglob(name))
        if len(found) != 1:
            sys.exit(f"{name}: нужен один файл, найдено {len(found)}")
        installers[platform["url"]] = found[0]

    rsync(installers.values(), target)
    for url, path in installers.items():
        if hashlib.sha256(download(url)).digest() != hashlib.sha256(path.read_bytes()).digest():
            sys.exit(f"{url}: на сайте не тот файл, latest.json не заменён")

    rsync([latest_path], target)
    published = json.loads(download(latest["platforms"]["linux-x86_64"]["url"].rsplit("/", 1)[0] + "/latest.json"))
    if published != latest:
        sys.exit("latest.json на сайте отличается от выложенного")
    print(f"Выложена версия {latest['version']}")


if __name__ == "__main__":
    main()
