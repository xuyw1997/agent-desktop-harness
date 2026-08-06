from __future__ import annotations
import csv
import json
import os
import re
from datetime import date, datetime
from pathlib import Path

ROW_RE = re.compile(r"^(\d+)\s+([a-z0-9]+)\s+(\d{2}-\d{2}-\d{4})(?:\s|$)", re.I)

class ChallengeLibrary:
    ROBOT_LIBRARY_SCOPE = "SUITE"

    @staticmethod
    def _new_windows(before, after):
        old_ids = {str(item.id) for item in before}
        return [item for item in after if str(item.id) not in old_ids]

    def select_new_challenge_window(self, before, after):
        matches = [item for item in self._new_windows(before, after)
                   if item.app.casefold() == "msedge.exe"
                   and "Automation Challenge - OCR" in (item.title or "")]
        if len(matches) != 1:
            raise AssertionError("Expected one new challenge Edge window, found "
                                 + repr([(x.id, x.title, x.pid) for x in matches]))
        return matches[0]

    @staticmethod
    def drag_coordinates(region):
        rect = region.rect
        return {"start_x": rect.x, "start_y": rect.y,
                "end_x": rect.x + rect.width - 1, "end_y": rect.y + rect.height - 1}

    @staticmethod
    def copy_target_or_none(observation):
        matches = [item for item in observation.elements if item.role == "button"
                   and item.name in {"复制所有文本", "Copy all text"}
                   and "enabled" in item.states and "visible" in item.states]
        if len(matches) > 1:
            raise AssertionError(f"Expected at most one copy button, found {len(matches)}")
        return None if not matches else (observation.element(matches[0].element_index), matches[0].name)

    @staticmethod
    def require_one_copy_target(targets):
        if len(targets) != 1:
            raise AssertionError(f"Expected one OCR copy target, found {len(targets)}")
        return targets[0]

    @staticmethod
    def table_rows(observation, page):
        rows = []
        for item in observation.elements:
            if item.role != "gridcell" or not item.name:
                continue
            match = ROW_RE.match(item.name.strip())
            if match:
                sequence, record_id, due_date = match.groups()
                rows.append({"sequence": int(sequence), "ID": record_id,
                             "DueDate": due_date, "page": int(page)})
        rows.sort(key=lambda row: row["sequence"])
        if len(rows) != 4:
            raise AssertionError(f"Expected four visible table rows, found {len(rows)}")
        return rows

    def assert_table_ready(self, observation):
        self.table_rows(observation, 1)
        return observation

    @staticmethod
    def current_page(observation):
        current = [item for item in observation.elements
                   if item.role == "link" and item.name in {"1", "2", "3"}
                   and item.class_name and "current" in item.class_name.split()]
        if len(current) != 1:
            raise AssertionError(f"Expected one current table page, found {len(current)}")
        return int(current[0].name)

    @staticmethod
    def eligible_rows(rows):
        today = date.today()
        return [row for row in rows
                if datetime.strptime(row["DueDate"], "%d-%m-%Y").date() <= today]

    @staticmethod
    def find_row_element(observation, row):
        matches = []
        for item in observation.elements:
            match = ROW_RE.match((item.name or "").strip()) if item.role == "gridcell" else None
            if match and match.group(2) == row["ID"] and match.group(3) == row["DueDate"]:
                matches.append(item)
        if len(matches) != 1:
            raise AssertionError(f"Expected one row for {row['ID']}, found {len(matches)}")
        return observation.element(matches[0].element_index)

    @staticmethod
    def get_invoice_url(observation, row):
        row_ref = ChallengeLibrary.find_row_element(observation, row)
        links = observation.descendants(row_ref, role="link", enabled=True, visible=True)
        if len(links) != 1 or not links[0].name:
            raise AssertionError(f"Expected one exposed invoice path for {row['ID']}")
        path = links[0].name.strip()
        if not re.fullmatch(r"/invoices/\d+\.jpg", path):
            raise AssertionError(f"Unexpected invoice path for {row['ID']}: {path!r}")
        return "https://rpachallengeocr.azurewebsites.net" + path
    @staticmethod
    def parse_invoice(text):
        clean = str(text).replace("\u00a0", " ")
        number = re.search(r"(?i)Invoice\s*#\s*(\d+)", clean)
        if number is None:
            number = re.search(r"(?m)^\s*#\s*(\d+)\s*$", clean)
        if number is None:
            raise AssertionError("Invoice number was not recognized")
        iso_date = re.search(r"\b(\d{4})-(\d{2})-(\d{2})\b", clean)
        if iso_date:
            year, month, day = iso_date.groups()
            invoice_date = f"{day}-{month}-{year}"
        else:
            textual = re.search(r"\b(Jan(?:uary)?|Feb(?:ruary)?|Mar(?:ch)?|Apr(?:il)?|May|"
                r"Jun(?:e)?|Jul(?:y)?|Aug(?:ust)?|Sep(?:tember)?|Oct(?:ober)?|"
                r"Nov(?:ember)?|Dec(?:ember)?)\s+(\d{1,2}),\s*(\d{4})\b", clean, re.I)
            if textual is None:
                raise AssertionError("Invoice date was not recognized")
            parsed = datetime.strptime(
                f"{textual.group(1)[:3]} {textual.group(2)} {textual.group(3)}", "%b %d %Y")
            invoice_date = parsed.strftime("%d-%m-%Y")
        if re.search(r"(?im)^\s*Aenean LLC\s*$", clean):
            company = "Aenean LLC"
        elif re.search(r"(?im)^\s*Sit Amet Corp\.?\s*$", clean):
            company = "Sit Amet Corp."
        else:
            raise AssertionError("Company name was not recognized")
        amounts = re.findall(r"(?<![\w.])[$€]?\s*(\d[\d,]*\.\d{2})(?!\w)", clean)
        if not amounts:
            raise AssertionError("Total due was not recognized")
        return {"InvoiceNo": number.group(1), "InvoiceDate": invoice_date,
                "CompanyName": company,
                "TotalDue": f"{float(amounts[-1].replace(',', '')):.2f}"}

    @staticmethod
    def merge_result(row, invoice):
        return {"ID": row["ID"], "DueDate": row["DueDate"],
                "InvoiceNo": invoice["InvoiceNo"], "InvoiceDate": invoice["InvoiceDate"],
                "CompanyName": invoice["CompanyName"], "TotalDue": invoice["TotalDue"]}

    @staticmethod
    def output_path(filename):
        root = Path(os.environ["ADH_RPA_OUTPUT_DIR"]).resolve()
        target = (root / filename).resolve()
        target.relative_to(root)
        return str(target)

    def write_slice_result(self, invoice):
        path = Path(self.output_path("slice-result.json"))
        path.write_text(json.dumps(invoice, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        return str(path)

    def write_result_csv(self, rows):
        path = Path(self.output_path("challenge-result.csv"))
        fields = ["ID", "DueDate", "InvoiceNo", "InvoiceDate", "CompanyName", "TotalDue"]
        with path.open("w", encoding="utf-8", newline="") as handle:
            writer = csv.DictWriter(handle, fieldnames=fields, lineterminator="\r\n")
            writer.writeheader()
            writer.writerows(rows)
        return str(path)

    @staticmethod
    def find_choose_file_button(observation):
        matches = [item for item in observation.elements if item.role == "button"
                   and item.name and ("choose file" in item.name.casefold()
                                     or "选择文件" in item.name or "未选择文件" in item.name)
                   and "enabled" in item.states]
        if len(matches) != 1:
            raise AssertionError(f"Expected one Choose File button, found {len(matches)}")
        return observation.element(matches[0].element_index)

    def select_file_dialog(self, before, after):
        matches = [item for item in self._new_windows(before, after)
                   if item.app.casefold() == "msedge.exe"]
        if len(matches) != 1:
            raise AssertionError("Expected one file dialog, found "
                                 + repr([(x.id, x.app, x.title) for x in matches]))
        return matches[0]

    @staticmethod
    def find_file_name_box(observation):
        matches = [item for item in observation.elements if item.role == "textbox"
                   and (str(item.automation_id or "") == "1148"
                        or "file name" in (item.name or "").casefold()
                        or "文件名" in (item.name or ""))
                   and "visible" in item.states]
        if len(matches) != 1:
            raise AssertionError(f"Expected one file-name box, found {len(matches)}")
        return observation.element(matches[0].element_index)

    @staticmethod
    def find_dialog_open_button(observation):
        matches = [item for item in observation.elements if item.role == "button"
                   and item.automation_id == "1" and item.class_name == "Button"
                   and "enabled" in item.states and "visible" in item.states]
        if len(matches) != 1:
            raise AssertionError(f"Expected one Open button, found {len(matches)}")
        return observation.element(matches[0].element_index)

    @staticmethod
    def success_is_visible(observation):
        tree = (observation.tree or "").casefold()
        return "congrats" in tree and "you beat the challenge" in tree
    @staticmethod
    def selected_file_should_be_visible(observation, filename):
        if filename.casefold() not in (observation.tree or "").casefold():
            raise AssertionError(f"Selected file {filename!r} is not visible")

    def write_run_report(self, rows, csv_path, screenshot_path, final_tree):
        root = Path(os.environ["ADH_RPA_OUTPUT_DIR"]).resolve()
        seconds = None
        match = re.search(r"You beat the challenge in\s+([0-9.]+)\s+seconds", str(final_tree), re.I)
        if match:
            seconds = float(match.group(1))
        payload = {"status": "success", "run_date": date.today().isoformat(),
                   "eligible_invoice_count": len(rows), "elapsed_seconds": seconds,
                   "rows": rows, "csv_path": csv_path, "final_screenshot": screenshot_path}
        json_path = root / "run-report.json"
        json_path.write_text(json.dumps(payload, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
        text_path = root / "run-report.txt"
        lines = ["RPA Challenge OCR run report", "Status: completed successfully",
                 f"Run date: {payload['run_date']}",
                 f"Eligible invoices submitted: {len(rows)}",
                 f"Elapsed seconds: {seconds if seconds is not None else 'see final screenshot'}",
                 f"CSV: {csv_path}", f"Final screenshot: {screenshot_path}"]
        text_path.write_text("\n".join(lines) + "\n", encoding="utf-8")
        return str(json_path)
    @staticmethod
    def challenge_status(observation):
        tree = (observation.tree or "").casefold()
        if "congrats" in tree and "you beat the challenge" in tree:
            return "success"
        if "failed" in tree and "not the result that we were looking for" in tree:
            return "failed"
        return "pending"
