"""Print lessons as a readable Markdown page. Usage: render.py <topic code>..."""

import json
import sys
from pathlib import Path

GRAMMAR = Path(__file__).resolve().parents[1]

LABEL = "AI soạn, đã kiểm tự động"
KIND_NAMES = {
    "choose_answer": "Chọn đáp án",
    "fill_blank": "Điền từ",
    "verb_form": "Chia động từ",
    "fix_error": "Tìm và sửa lỗi",
    "reorder": "Sắp xếp",
    "combine": "Ghép câu",
    "rewrite": "Viết lại",
}


def bilingual(value):
    return [f"- Tiếng Việt: {value['vi']}", f"- English: {value['en']}"]


def render_exercise(item):
    lines = [
        f"**{item['id']}** · {KIND_NAMES[item['kind']]} · `{item['error_code']}`",
        "",
        f"- Yêu cầu: {item['instruction']['vi']} / {item['instruction']['en']}",
        f"- Đề: {item['text']}",
    ]
    if item["options"]:
        lines.append(f"- Lựa chọn: {' · '.join(item['options'])}")
    if item["pieces"]:
        lines.append(f"- Mảnh ghép: {' · '.join(item['pieces'])}")
    lines.append(f"- **Đáp án:** {' · '.join(item['accepted'])}")
    lines.append(f"- Giải thích: {item['explanation']['vi']}")
    lines.append(f"- Explanation: {item['explanation']['en']}")
    return lines + [""]


def render_lesson(lesson):
    lines = [
        f"# {lesson['code']}: {lesson['title']['vi']} ({lesson['title']['en']})",
        "",
        f"*{LABEL}* · Bậc {lesson['level']}",
        "",
        "## Ví dụ",
        "",
    ]
    lines += [f"- {e['sentence']} ({e['translation_vi']})" for e in lesson["examples"]]
    lines += ["", "## Quy tắc", ""] + bilingual(lesson["rule"])
    lines += ["", "## Lỗi người Việt hay mắc", ""]
    for mistake in lesson["common_mistakes"]:
        lines.append(f"- Sai: {mistake['wrong']} → Đúng: {mistake['right']}")
        lines.append(f"  - {mistake['note']['vi']}")
        lines.append(f"  - {mistake['note']['en']}")
    lines += ["", "## Bài tập", ""]
    for item in lesson["exercises"]:
        lines += render_exercise(item)
    lines += ["## Dùng thật", ""] + bilingual(lesson["use_task"])
    lines += ["", "## Nguồn tham khảo", ""]
    lines += [f"- [{s['title']}]({s['url']}) · {s['licence']}" for s in lesson["sources"]]
    return "\n".join(lines) + "\n"


def render(codes):
    pages = []
    for code in codes:
        text = (GRAMMAR / "topics" / f"{code}.json").read_text(encoding="utf-8")
        pages.append(render_lesson(json.loads(text)))
    return "\n---\n\n".join(pages)


def main(codes):
    if not codes:
        print(__doc__)
        return 2
    sys.stdout.write(render(codes))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
