# Own Models and Connectors control comparison

This is the comparison before edits. CSS lines refer to Electron’s `apps/desktop/src/renderer/src/shell.css`. Rust lines refer to the source at the start of the audit.

| Control | State | Winning CSS | Rust source | Equal |
|---|---|---|---|---|
| Own Models Name, Model, Address and Key | Rest, hover and focus | 10821–10829, 10846–10861 | own_models_card.rs:278–305 | Yes. A focused input has the neutral edge and three-point glow. Hover alone keeps the edge. |
| Own Models Uses tools switches | Off, on, hover and focus | 3788–3817, 18802–18835 and tokens.css:1007–1023 | own_models_card.rs:339–348, 403–415 and look/controls.rs:199–242 | Shared switch behavior with the track fix. Both remain available during Test. |
| Own Models kept Test, draft Test and Remove | Hover, focus, disabled | 690–713 and tokens.css:1007–1023 | own_models_card.rs:349–380, 422–425 and look/controls.rs:79–99 | Colors and focus match. Rust omits the border from the horizontal content inset. Test stays labeled Test and only the pending Test is disabled. Remove stays available. |
| Own Models Add model | Hover, focus, disabled | 11317–11340 and tokens.css:1007–1023 | own_models_card.rs:426–427 | Disabled opacity matches. Rust omits the transparent border inset. Electron also disables Add and Test while its asynchronous Add runs (OwnModels.tsx:122–145, 213–226). Rust saves synchronously. |
| Own Models Test and Add receipts | Testing, success and failure | 12659–12663, 19019–19021 | own_models_card.rs:129–178, 205–224, 334–336, 429–432 | Secondary and amber tones agree. Add clears the form on success and retains its fields on error. |
| Connector Name and Command/Address | Rest, hover and focus | 10821–10829, 10846–10861 | add_connector.rs:254–274 | The edge matches. Rust uses a keyboard-focus ring for the glow. Electron’s editable input shows the glow for pointer focus too. |
| Connector Command and Web address | Hover and keyboard focus | 3624–3649, 8513–8515 | add_connector.rs:304–321 | Yes. The active segment retains its thumb and ink. The inactive segment changes fill and ink, and focus has zero offset. |
| Connector Give it to buttons | Hover and keyboard focus | 8524–8548 and tokens.css:1007–1023 | add_connector.rs:324–360 | Yes. The selected state wins over hover. The choices remain editable while a request is pending. |
| Connector Start, Cancel, Undo, Check again and Copy report | Hover, focus, disabled and busy labels | 690–713 and tokens.css:1007–1023 | add_connector.rs:284–298, 417–426, 463–475 and connectors_section.rs:282–290 | Yes. Start is held while busy. Cancel and Undo are held while busy. Check again is held while reading. Copy report depends on whether the list is available. |
| Connector Add | Hover, focus, disabled and Adding label | 11317–11340 and tokens.css:1007–1023 | add_connector.rs:363–368, 424–426 | Label, ink and disabled opacity match. Rust omits the transparent border inset. |
| Connector error, per-agent result, and copied report | Alert, saved receipt and refusal | 7831–7835, 8556–8580, 19019–19021, 25744–25750 | add_connector.rs:430–478 and connectors_section.rs:84–104, 292–294 | Yes. The amber alert and per-agent receipts agree, and health notices use the secondary note treatment. |
