# OCR invoice challenge example

This is the agent-authored Robot Framework workflow used to complete the public
[RPA Challenge OCR](https://rpachallengeocr.azurewebsites.net/). It:

1. reads the challenge table through the visible Edge accessibility surface;
2. opens each eligible invoice image;
3. selects the invoice region with Windows Text Extractor (`Win+Shift+T`);
4. parses the clipboard text and writes the required CSV inside the ADH run output;
5. uploads the CSV through the native Windows file dialog; and
6. verifies `CONGRATS` and saves a final screenshot and run report.

## Verified run evidence

[![Unedited RPA Challenge OCR completion screenshot showing CONGRATS and 55.2 seconds](evidence/ocr-challenge-complete.png)](evidence/ocr-challenge-complete.png)

This unedited completion screenshot is from the verified ADH run described in the
repository showcase: 6 eligible invoices, 105 completed ADH actions, and no partial
effects.

Microsoft Edge and Windows Text Extractor must be available, and the desktop must
remain interactive and unlocked.

From the repository root:

```powershell
adh rpa validate .\examples\rpa\ocr-invoice-challenge `
  --vars .\examples\rpa\ocr-invoice-challenge\testdata\sample-input.json `
  --task "Complete OCR Challenge"

adh rpa run .\examples\rpa\ocr-invoice-challenge `
  --vars .\examples\rpa\ocr-invoice-challenge\testdata\sample-input.json `
  --task "Complete OCR Challenge" `
  --output-root "$env:TEMP\adh-example-output"
```

The workflow was last verified against the live site on August 5, 2026. The site
is independent of ADH and may change its UI or challenge data later.
