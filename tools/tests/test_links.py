"""Links between the documents lead somewhere."""
import re
import subprocess
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
HERE = "https://github.com/hofheinz/browser/"


def without_code(path):
    return re.sub(r"```.*?```", "", path.read_text(), flags=re.S)


def anchors(path):
    for heading in re.findall(r"^#+ (.*)$", without_code(path), re.M):
        yield re.sub(r"[^\w\- ]", "", heading).strip().lower().replace(" ", "-")


class Links(unittest.TestCase):
    def test_all(self):
        files = subprocess.run(["git", "ls-files", "*.md"], cwd=ROOT, capture_output=True, text=True, check=True).stdout.split()
        self.assertIn("README.md", files)
        for name in files:
            for link in re.findall(r"\]\(([^)\s]+)\)", without_code(ROOT / name)):
                target = re.sub(rf"^{HERE}(blob|tree)/main/", "/", link)
                if "://" in target:
                    continue
                path, _, anchor = target.partition("#")
                file = ROOT / path[1:] if path.startswith("/") else (ROOT / name).parent / path if path else ROOT / name
                with self.subTest(file=name, link=link):
                    self.assertTrue(file.exists())
                    if anchor and file.suffix == ".md":
                        self.assertIn(anchor, list(anchors(file)))


if __name__ == "__main__":
    unittest.main()
