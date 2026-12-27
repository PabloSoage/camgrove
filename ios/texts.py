"""The words of the app: those of Android (android/app/src/main/res), so that they are written only once."""

import json
import pathlib
import xml.etree.ElementTree as ET

HERE = pathlib.Path(__file__).resolve().parent
RES = HERE.parent / "android" / "app" / "src" / "main" / "res"

for language, folder in (("en", "values"), ("es", "values-es")):
    out = HERE / "build" / "texts" / f"{language}.lproj"
    out.mkdir(parents=True, exist_ok=True)
    lines = []
    for text in ET.parse(RES / folder / "strings.xml").getroot().iter("string"):
        words = (text.text or "").replace("\\'", "'").replace('\\"', '"').replace("\\n", "\n")
        lines.append(f"{json.dumps(text.get('name'))} = {json.dumps(words, ensure_ascii=False)};\n")
    (out / "Localizable.strings").write_text("".join(lines), encoding="utf-8")
