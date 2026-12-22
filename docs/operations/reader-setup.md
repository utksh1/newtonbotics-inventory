# Lab card reader setup

## Current status

The browser keyboard reader adapter is implemented and unit-tested. The live reader check is still pending: this coding session is on macOS 27.2 (Apple silicon), and `system_profiler SPUSBDataType` returned no USB device entries. This environment is not confirmed to be the lab PC, so no reader model or card output has been inferred and no university card has been tapped here.

The current transport is `keyboardReader`, which supports a reader that types an identifier into the browser and ends the scan with Enter. Confirm that behavior on the authorized lab PC before enabling card use there. If the reader uses serial or another HID protocol instead, record the device details and add an origin-restricted local bridge before deployment.

## Complete the lab PC diagnostic

1. Sign in to the lab PC and connect the reader. Record the reader manufacturer and model from its label or the operating system device list.
2. Open a plain text editor and tap one university card. Do not write to, reprogram, or otherwise modify the card.
3. Record exactly what appears, including any prefix, suffix, separators, encoding, and capitalization. Repeat with at least three cards and verify each result is stable.
4. Confirm that the browser receives the same sequence on `/kiosk` and that an active text input does not trigger a card read.
5. Record the outcome below. If it types the identifier and finishes with Enter, keep `keyboardReader`. Otherwise, document the observed interface and implement a local bridge with requests restricted to the application origin.

## Diagnostic record

| Field | Result |
| --- | --- |
| Test date and operator | Pending lab PC check |
| Lab PC operating system | Pending lab PC check |
| Reader manufacturer and model | Pending lab PC check |
| Prefix | Pending lab PC check |
| Suffix | Pending lab PC check |
| Character encoding and separators | Pending lab PC check |
| Repeatability across three cards | Pending lab PC check |
| Selected transport | `keyboardReader` implementation; live compatibility pending |
| Live kiosk verification | Pending lab PC check |

## Browser behavior

`normalizeIdentifier` removes whitespace, control characters, and colons, then uppercases ASCII letters to match the API. The keyboard adapter emits a completed scan on its configured suffix, discards incomplete scans after a short stall, ignores focused text inputs, and suppresses the same identifier for 1500 ms. Student ID entry remains available as a manual fallback.
