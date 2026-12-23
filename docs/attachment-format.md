# Attachment format

**Export attachment** writes the annotated image and a small manifest so
another program can import the capture and check that it arrived intact.
Capture writes both files locally. It sends nothing and needs no account.

No program is known to read this format yet. The rules below are for
anyone who writes a reader.

## Files

Both files go in `Attachments` inside the save folder.

| File | Content |
| --- | --- |
| `<sha256>.png` | The flattened image, exactly as Copy and Save produce it. |
| `<sha256>.axio-capture.json` | The manifest. |

`<sha256>` is the lowercase hex SHA-256 of the PNG bytes. The original
crop, the editor history and any redacted pixels are never written.

## Manifest, version 1

```json
{
  "schema_version": 1,
  "media_type": "image/png",
  "file": "<sha256>.png",
  "sha256": "<sha256>",
  "width": 930,
  "height": 488
}
```

There are exactly six fields. `width` and `height` are image pixels. The
manifest holds no path, user name, time, window title or application
name.

## What Capture guarantees

- The PNG is at most 32 MiB and has non-zero dimensions.
- Each file is created exclusively. Exporting the same image again
  leaves both files unchanged. Capture refuses to replace a file of the
  same name that holds different bytes.
- If the export fails, the editor reports the failure and keeps the
  draft. Copy, Save and Save As still work without capturing again.

## What a reader must check

Given the manifest path:

1. Require exactly the six fields, `schema_version` 1 and `media_type`
   `image/png`. Refuse anything else, including a higher version.
2. Require `file` to equal `<sha256>.png` and the manifest name to equal
   `<sha256>.axio-capture.json`. Read the image from the manifest's own
   folder. Never follow a path from the manifest.
3. Hash the image bytes and compare with `sha256`.
4. Decode the PNG and compare its dimensions with `width` and `height`.

If a check fails, offer the PNG the person selected as an ordinary image
or stop. Never send an attachment anywhere without the person asking.

## Changes

Adding, removing or renaming a field, changing a field's meaning, the
file naming or the folder name needs a new `schema_version`. The
`axio-capture` file suffix stays for existing copies.

## Verify

```sh
cd src-tauri && cargo test --locked handoff
```

The tests in `src-tauri/src/handoff.rs` export a redacted image to a
temporary folder with no network. A separate reader then follows the
four checks above and recovers the same pixels. It refuses a changed
image, a version 2 manifest and an extra field.
