# Usage state comparison

The Settings request refers to the Usage surface. In the current source both apps present it as a dialog. The Electron component is `components/UsageDialog.tsx`. CSS line numbers in this table refer to `shell.css` at `3f8b2e0b2`.

| State | Electron | Native comparison |
|---|---|---|
| No read yet | :57–75,105–110 shows “Adding it up…”, no sections, and keeps the footer and range choices. CSS :24026–24029,24057–24061. | Same hierarchy and controls in `usage_panel.rs:154–214,370–384`. The header Close glyph was 14px instead of the component’s 13px. |
| Loaded, no limit read | :112–139,182–188 orders Activity, Limits, Models. Missing limits and no models each have their own words. CSS :24031–24067. | Same order and receipts in `usage_panel.rs:185–192,254–274,276–289`. |
| One or many agents | :141–178 uses a 15px runtime mark, one named account card per reading, and retains empty grid slots. :190–224 puts the model with most turns first and gives its mark 14px. CSS :24064–24088,24305–24349. | Same card arrangement and table order. Electron iterates its reading map in insertion order. Rust currently sorts account keys from unordered source maps, so receipt order is not guaranteed to match. |
| At the limit | :162–172 keeps the bar readable, reports 0% left and keeps range and Close available. CSS :24109–24138 uses the six-point clipped track and red fill at 100%. | Same meter branches in `usage_panel.rs:422–450`. |
| Failed read | :63–70,107–110,234–239 uses an alert when there is no cached summary. It retains the range choices and footer. | Same behavior in `usage_panel.rs:89–105,192–198,370–384`. A cached summary stays visible after a failed refresh. |
| Reset time passes while open | :76–80 computes expiration on each render. :151–158 removes the meter and shows “reset since” after expiration. CSS :24141–24149 supplies the later reset ink. The component starts no timer of its own. | Native uses the render clock and the same expired presentation. Both need a redraw for the label and meter to change. A mounted test advances the clock with the same dialog open and redraws it. |
