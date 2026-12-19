"""Evaluate on the independent Russian Elegies corpus. No source poems are committed."""
import csv
import io
import json
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
from urllib.request import urlopen
from zipfile import ZipFile

REV = "82436f9c9a28bb94af2b758dfed241d04ca7b4fe"
URL = "https://codeload.github.com/tonyamart/rus_elegies/zip/" + REV
LABELS = {"Я": "Ямб", "Х": "Хорей", "Амф": "Амфибрахий", "Ан": "Анапест", "Д": "Дактиль"}


def main():
    root = Path(__file__).resolve().parents[1]
    if len(sys.argv) > 1:
        archive = Path(sys.argv[1]).read_bytes()
    else:
        with urlopen(URL, timeout=60) as response:
            archive = response.read()
    with ZipFile(io.BytesIO(archive)) as corpus:
        data = corpus.read(f"rus_elegies-{REV}/Plots_and_tests/periodicals_wnumb-of-lines.csv")
    rows = list(csv.DictReader(io.StringIO(data.decode("utf-8"))))
    if len(rows) != 390 or len({row["id"] for row in rows}) != 390:
        raise ValueError("Unexpected corpus size or duplicate IDs")
    poems = [(LABELS[r["Meter"]], r["text"]) for r in rows if r["Meter"] in LABELS]
    if len(poems) != 382:
        raise ValueError("Unexpected number of poems with regular meter")
    with TemporaryDirectory() as tmp:
        fixture = Path(tmp) / "elegies.json"
        fixture.write_bytes(json.dumps(poems, ensure_ascii=False).encode())
        subprocess.run(["cargo", "run", "--profile", "diagnostics", "--locked", "--features", "smoke",
                        "--", "--evaluate-meter", str(fixture)], cwd=root, check=True)
        print(fixture.with_suffix(".report").read_text(encoding="utf-8"))


if __name__ == "__main__":
    main()
