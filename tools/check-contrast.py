#!/usr/bin/env python3
# SPDX-FileCopyrightText: The Foliolight Contributors
# SPDX-License-Identifier: Apache-2.0
"""Verify WCAG 2.1 AA contrast ratios and color-vision-deficiency separation
for Foliolight's design tokens in app/ui/src/styles/tokens.css.

Checks performed (both light and dark themes):
  1. Every declared foreground/background pair meets WCAG 2.1 AA:
       - 4.5:1 minimum for text
       - 3.0:1 minimum for controls, focus indicators, meaningful borders,
         status icons, and chart series colors against their surface
  2. The prefers-color-scheme: dark block stays identical to [data-theme="dark"].
  3. Color-vision-deficiency (CVD) simulation of the 8-color chart palette
     (--chart-1 through --chart-8) under normal vision, deuteranopia,
     protanopia, and tritanopia using Machado et al. (2009) severe (1.0)
     dichromacy matrices in linear sRGB, evaluated via CIEDE2000 (Delta E 00)
     in CIELAB (D65). Adjacent chart colors, including wrap-around (8 -> 1),
     must maintain Delta E 00 >= 10.0.

Exits 0 on pass, 1 on any violation. Standard library only.
"""

from __future__ import annotations

import argparse
import math
import re
import sys
from pathlib import Path

DEFAULT_TOKENS_PATH = (
    Path(__file__).resolve().parent.parent
    / "app"
    / "ui"
    / "src"
    / "styles"
    / "tokens.css"
)

# Minimum perceptual difference (CIEDE2000) between adjacent chart colors
# under normal vision and simulated severe dichromacy.
# Reference: ~2.3 is a just-noticeable difference; >= 10.0 ensures clear
# distinction for thin bars, donut slices, and legend swatches.
CVD_MIN_DELTA_E00 = 10.0

# Machado, Oliveira, and Fernandes (2009) severe (severity = 1.0) CVD
# simulation matrices operating on linearized sRGB channels.
CVD_MATRICES: dict[str, tuple[tuple[float, float, float], ...]] = {
    "protanopia": (
        (0.152286, 1.052583, -0.204868),
        (0.114503, 0.786281, 0.099216),
        (-0.003882, -0.048116, 1.051998),
    ),
    "deuteranopia": (
        (0.367322, 0.860646, -0.227968),
        (0.280085, 0.672501, 0.047413),
        (-0.011820, 0.042940, 0.968881),
    ),
    "tritanopia": (
        (1.255528, -0.076749, -0.178779),
        (-0.078411, 0.930809, 0.147602),
        (0.004733, 0.691367, 0.303900),
    ),
}

# Every declared foreground/background pair from docs/design/design-system.md.
# Tuple format: (label, foreground_token, background_token, min_ratio, category)
CONTRAST_PAIRS: list[tuple[str, str, str, float, str]] = [
    # --- Body & chrome text (4.5:1) ---
    ("Primary text on surface", "--text-primary", "--bg-surface", 4.5, "text"),
    ("Primary text on canvas", "--text-primary", "--bg-canvas", 4.5, "text"),
    ("Primary text on subtle surface", "--text-primary", "--bg-surface-subtle", 4.5, "text"),
    ("Primary text on hover surface", "--text-primary", "--bg-surface-hover", 4.5, "text"),
    ("Primary text on active surface", "--text-primary", "--bg-surface-active", 4.5, "text"),
    ("Primary text on selection", "--text-primary", "--accent-selection-bg", 4.5, "text"),
    ("Secondary text on surface", "--text-secondary", "--bg-surface", 4.5, "text"),
    ("Secondary text on canvas", "--text-secondary", "--bg-canvas", 4.5, "text"),
    ("Secondary text on subtle surface", "--text-secondary", "--bg-surface-subtle", 4.5, "text"),
    ("Secondary text on hover surface", "--text-secondary", "--bg-surface-hover", 4.5, "text"),
    ("Secondary text on selection", "--text-secondary", "--accent-selection-bg", 4.5, "text"),
    ("Muted text on surface", "--text-muted", "--bg-surface", 4.5, "text"),
    ("Muted text on canvas", "--text-muted", "--bg-canvas", 4.5, "text"),
    ("Muted text on subtle surface", "--text-muted", "--bg-surface-subtle", 4.5, "text"),
    ("Inverse text on primary text bg", "--text-inverse", "--text-primary", 4.5, "text"),

    # --- Accent text, links, and primary button fills (4.5:1 text) ---
    ("Primary button text on accent fill", "--accent-on-fill", "--accent-fill", 4.5, "text"),
    ("Primary button text on accent hover", "--accent-on-fill", "--accent-fill-hover", 4.5, "text"),
    ("Primary button text on accent active", "--accent-on-fill", "--accent-fill-active", 4.5, "text"),
    ("Link / accent text on surface", "--accent-text", "--bg-surface", 4.5, "text"),
    ("Link / accent text on canvas", "--accent-text", "--bg-canvas", 4.5, "text"),
    ("Link / accent text on subtle surface", "--accent-text", "--bg-surface-subtle", 4.5, "text"),
    ("Link / accent text on selection", "--accent-text", "--accent-selection-bg", 4.5, "text"),
    ("Link / accent hover text on surface", "--accent-text-hover", "--bg-surface", 4.5, "text"),
    ("Link / accent hover text on canvas", "--accent-text-hover", "--bg-canvas", 4.5, "text"),

    # --- Controls, focus ring, meaningful borders (3.0:1) ---
    ("Focus ring on surface", "--focus-ring", "--bg-surface", 3.0, "control"),
    ("Focus ring on canvas", "--focus-ring", "--bg-canvas", 3.0, "control"),
    ("Focus ring on subtle surface", "--focus-ring", "--bg-surface-subtle", 3.0, "control"),
    ("Focus ring on hover surface", "--focus-ring", "--bg-surface-hover", 3.0, "control"),
    ("Focus ring on selection", "--focus-ring", "--accent-selection-bg", 3.0, "control"),
    ("Accent border / active tab on surface", "--accent-border", "--bg-surface", 3.0, "control"),
    ("Accent border / active tab on canvas", "--accent-border", "--bg-canvas", 3.0, "control"),
    ("Accent border / active tab on subtle", "--accent-border", "--bg-surface-subtle", 3.0, "control"),
    ("Accent selection bar on selection bg", "--accent-border", "--accent-selection-bg", 3.0, "control"),
    ("Strong control border on surface", "--border-strong", "--bg-surface", 3.0, "control"),
    ("Strong control border on canvas", "--border-strong", "--bg-canvas", 3.0, "control"),
    ("Strong control border on subtle", "--border-strong", "--bg-surface-subtle", 3.0, "control"),

    # --- Status: Matches / Success ---
    ("Matches text on matches bg", "--status-matches-text", "--status-matches-bg", 4.5, "text"),
    ("Matches text on surface", "--status-matches-text", "--bg-surface", 4.5, "text"),
    ("Matches icon on matches bg", "--status-matches-icon", "--status-matches-bg", 3.0, "control"),
    ("Matches icon on surface", "--status-matches-icon", "--bg-surface", 3.0, "control"),
    ("Matches border on surface", "--status-matches-border", "--bg-surface", 3.0, "control"),
    ("Matches border on matches bg", "--status-matches-border", "--status-matches-bg", 3.0, "control"),

    # --- Status: Looks like ---
    ("Looks-like text on looks-like bg", "--status-lookslike-text", "--status-lookslike-bg", 4.5, "text"),
    ("Looks-like text on surface", "--status-lookslike-text", "--bg-surface", 4.5, "text"),
    ("Looks-like icon on looks-like bg", "--status-lookslike-icon", "--status-lookslike-bg", 3.0, "control"),
    ("Looks-like icon on surface", "--status-lookslike-icon", "--bg-surface", 3.0, "control"),
    ("Looks-like border on surface", "--status-lookslike-border", "--bg-surface", 3.0, "control"),
    ("Looks-like border on looks-like bg", "--status-lookslike-border", "--status-lookslike-bg", 3.0, "control"),

    # --- Status: Not recognized ---
    ("Not-recognized text on bg", "--status-unrecognized-text", "--status-unrecognized-bg", 4.5, "text"),
    ("Not-recognized text on surface", "--status-unrecognized-text", "--bg-surface", 4.5, "text"),
    ("Not-recognized icon on bg", "--status-unrecognized-icon", "--status-unrecognized-bg", 3.0, "control"),
    ("Not-recognized icon on surface", "--status-unrecognized-icon", "--bg-surface", 3.0, "control"),
    ("Not-recognized border on surface", "--status-unrecognized-border", "--bg-surface", 3.0, "control"),
    ("Not-recognized border on bg", "--status-unrecognized-border", "--status-unrecognized-bg", 3.0, "control"),

    # --- Status: Warning ---
    ("Warning text on warning bg", "--status-warning-text", "--status-warning-bg", 4.5, "text"),
    ("Warning text on surface", "--status-warning-text", "--bg-surface", 4.5, "text"),
    ("Warning icon on warning bg", "--status-warning-icon", "--status-warning-bg", 3.0, "control"),
    ("Warning icon on surface", "--status-warning-icon", "--bg-surface", 3.0, "control"),
    ("Warning border on surface", "--status-warning-border", "--bg-surface", 3.0, "control"),
    ("Warning border on warning bg", "--status-warning-border", "--status-warning-bg", 3.0, "control"),

    # --- Status: Danger ---
    ("Danger text on danger bg", "--status-danger-text", "--status-danger-bg", 4.5, "text"),
    ("Danger text on surface", "--status-danger-text", "--bg-surface", 4.5, "text"),
    ("Danger icon on danger bg", "--status-danger-icon", "--status-danger-bg", 3.0, "control"),
    ("Danger icon on surface", "--status-danger-icon", "--bg-surface", 3.0, "control"),
    ("Danger border on surface", "--status-danger-border", "--bg-surface", 3.0, "control"),
    ("Danger border on danger bg", "--status-danger-border", "--status-danger-bg", 3.0, "control"),

    # --- Status: Info ---
    ("Info text on info bg", "--status-info-text", "--status-info-bg", 4.5, "text"),
    ("Info text on surface", "--status-info-text", "--bg-surface", 4.5, "text"),
    ("Info icon on info bg", "--status-info-icon", "--status-info-bg", 3.0, "control"),
    ("Info icon on surface", "--status-info-icon", "--bg-surface", 3.0, "control"),
    ("Info border on surface", "--status-info-border", "--bg-surface", 3.0, "control"),
    ("Info border on info bg", "--status-info-border", "--status-info-bg", 3.0, "control"),

    # --- Status: Neutral ---
    ("Neutral text on neutral bg", "--status-neutral-text", "--status-neutral-bg", 4.5, "text"),
    ("Neutral text on surface", "--status-neutral-text", "--bg-surface", 4.5, "text"),
    ("Neutral icon on neutral bg", "--status-neutral-icon", "--status-neutral-bg", 3.0, "control"),
    ("Neutral icon on surface", "--status-neutral-icon", "--bg-surface", 3.0, "control"),
    ("Neutral border on surface", "--status-neutral-border", "--bg-surface", 3.0, "control"),
    ("Neutral border on neutral bg", "--status-neutral-border", "--status-neutral-bg", 3.0, "control"),

    # --- Chart series against chart surfaces (3.0:1) ---
    ("Chart 1 on surface", "--chart-1", "--bg-surface", 3.0, "chart"),
    ("Chart 2 on surface", "--chart-2", "--bg-surface", 3.0, "chart"),
    ("Chart 3 on surface", "--chart-3", "--bg-surface", 3.0, "chart"),
    ("Chart 4 on surface", "--chart-4", "--bg-surface", 3.0, "chart"),
    ("Chart 5 on surface", "--chart-5", "--bg-surface", 3.0, "chart"),
    ("Chart 6 on surface", "--chart-6", "--bg-surface", 3.0, "chart"),
    ("Chart 7 on surface", "--chart-7", "--bg-surface", 3.0, "chart"),
    ("Chart 8 on surface", "--chart-8", "--bg-surface", 3.0, "chart"),
    ("Chart 1 on subtle surface", "--chart-1", "--bg-surface-subtle", 3.0, "chart"),
    ("Chart 2 on subtle surface", "--chart-2", "--bg-surface-subtle", 3.0, "chart"),
    ("Chart 3 on subtle surface", "--chart-3", "--bg-surface-subtle", 3.0, "chart"),
    ("Chart 4 on subtle surface", "--chart-4", "--bg-surface-subtle", 3.0, "chart"),
    ("Chart 5 on subtle surface", "--chart-5", "--bg-surface-subtle", 3.0, "chart"),
    ("Chart 6 on subtle surface", "--chart-6", "--bg-surface-subtle", 3.0, "chart"),
    ("Chart 7 on subtle surface", "--chart-7", "--bg-surface-subtle", 3.0, "chart"),
    ("Chart 8 on subtle surface", "--chart-8", "--bg-surface-subtle", 3.0, "chart"),
    ("Chart axis on surface", "--chart-axis", "--bg-surface", 3.0, "chart"),

    # --- Matrix heatmap cells (4.5:1 text inside shaded cells) ---
    ("Matrix level 0 muted text", "--text-muted", "--chart-matrix-0", 4.5, "text"),
    ("Matrix level 1 primary text", "--text-primary", "--chart-matrix-1", 4.5, "text"),
    ("Matrix level 2 primary text", "--text-primary", "--chart-matrix-2", 4.5, "text"),
    ("Matrix level 3 strong text", "--chart-matrix-on-strong", "--chart-matrix-3", 4.5, "text"),
    ("Matrix level 4 strong text", "--chart-matrix-on-strong", "--chart-matrix-4", 4.5, "text"),

    # --- Source view syntax highlighting (4.5:1 text on surface) ---
    ("Syntax key on surface", "--syntax-key", "--bg-surface", 4.5, "text"),
    ("Syntax string on surface", "--syntax-string", "--bg-surface", 4.5, "text"),
    ("Syntax number on surface", "--syntax-number", "--bg-surface", 4.5, "text"),
    ("Syntax boolean on surface", "--syntax-boolean", "--bg-surface", 4.5, "text"),
    ("Syntax null on surface", "--syntax-null", "--bg-surface", 4.5, "text"),
    ("Syntax punctuation on surface", "--syntax-punctuation", "--bg-surface", 4.5, "text"),
]

CHART_TOKENS = [f"--chart-{i}" for i in range(1, 9)]


def strip_css_comments(css: str) -> str:
    return re.sub(r"/\*.*?\*/", "", css, flags=re.DOTALL)


def extract_hex_vars(block_body: str) -> dict[str, str]:
    found: dict[str, str] = {}
    for match in re.finditer(r"(--[a-z0-9-]+)\s*:\s*(#[0-9a-fA-F]{6})\s*;", block_body):
        found[match.group(1)] = match.group(2).upper()
    return found


def parse_theme_blocks(css_text: str) -> dict[str, dict[str, str]]:
    """Extract hex custom properties for light, dark, and prefers-color-scheme: dark."""
    clean = strip_css_comments(css_text)

    def find_braced_body(start_index: int) -> tuple[str, int]:
        depth = 0
        body_start = -1
        for idx in range(start_index, len(clean)):
            ch = clean[idx]
            if ch == "{":
                if depth == 0:
                    body_start = idx + 1
                depth += 1
            elif ch == "}":
                depth -= 1
                if depth == 0:
                    return clean[body_start:idx], idx + 1
        raise ValueError("Unclosed CSS block in tokens.css")

    themes: dict[str, dict[str, str]] = {
        "light": {},
        "dark": {},
        "dark-media": {},
    }

    # Walk top-level blocks.
    pos = 0
    length = len(clean)
    while pos < length:
        brace = clean.find("{", pos)
        if brace == -1:
            break
        selector = " ".join(clean[pos:brace].split())
        body, next_pos = find_braced_body(brace)
        pos = next_pos

        if selector.startswith("@media"):
            if "prefers-color-scheme: dark" in selector:
                inner_brace = body.find("{")
                if inner_brace != -1:
                    inner_body = body[inner_brace + 1 : body.rfind("}")]
                    themes["dark-media"].update(extract_hex_vars(inner_body))
            # Ignore forced-colors and prefers-reduced-motion here.
            continue

        if ':root[data-theme="dark"]' in selector:
            themes["dark"].update(extract_hex_vars(body))
        elif ':root[data-theme="light"]' in selector:
            themes["light"].update(extract_hex_vars(body))

    return themes


def hex_to_srgb(value: str) -> tuple[float, float, float]:
    h = value.lstrip("#")
    return (
        int(h[0:2], 16) / 255.0,
        int(h[2:4], 16) / 255.0,
        int(h[4:6], 16) / 255.0,
    )


def srgb_to_linear(channel: float) -> float:
    if channel <= 0.04045:
        return channel / 12.92
    return ((channel + 0.055) / 1.055) ** 2.4


def relative_luminance(hex_color: str) -> float:
    r, g, b = (srgb_to_linear(c) for c in hex_to_srgb(hex_color))
    return 0.2126 * r + 0.7152 * g + 0.0722 * b


def contrast_ratio(fg: str, bg: str) -> float:
    l1 = relative_luminance(fg)
    l2 = relative_luminance(bg)
    lighter, darker = (l1, l2) if l1 >= l2 else (l2, l1)
    return (lighter + 0.05) / (darker + 0.05)


def simulate_cvd_linear(
    rgb_lin: tuple[float, float, float], kind: str
) -> tuple[float, float, float]:
    if kind == "normal":
        return rgb_lin
    matrix = CVD_MATRICES[kind]
    r, g, b = rgb_lin
    return tuple(
        max(0.0, min(1.0, row[0] * r + row[1] * g + row[2] * b))
        for row in matrix
    )


def linear_rgb_to_lab(rgb_lin: tuple[float, float, float]) -> tuple[float, float, float]:
    r, g, b = rgb_lin
    # Linear sRGB to CIE XYZ (D65 reference white)
    x = 0.4124564 * r + 0.3575761 * g + 0.1804375 * b
    y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b
    z = 0.0193339 * r + 0.1191920 * g + 0.9503041 * b

    xn, yn, zn = 0.95047, 1.00000, 1.08883

    def f(t: float) -> float:
        return t ** (1.0 / 3.0) if t > 0.008856 else (7.787 * t) + (16.0 / 116.0)

    fx, fy, fz = f(x / xn), f(y / yn), f(z / zn)
    return (116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))


def delta_e_2000(
    lab1: tuple[float, float, float], lab2: tuple[float, float, float]
) -> float:
    """Compute CIEDE2000 perceptual color difference."""
    l1, a1, b1 = lab1
    l2, a2, b2 = lab2
    c1 = math.hypot(a1, b1)
    c2 = math.hypot(a2, b2)
    c_bar = 0.5 * (c1 + c2)
    c_bar7 = c_bar ** 7
    g = 0.5 * (1.0 - math.sqrt(c_bar7 / (c_bar7 + 25.0 ** 7)))

    a1p = (1.0 + g) * a1
    a2p = (1.0 + g) * a2
    c1p = math.hypot(a1p, b1)
    c2p = math.hypot(a2p, b2)

    def hue_prime(ap: float, bp: float) -> float:
        if ap == 0.0 and bp == 0.0:
            return 0.0
        deg = math.degrees(math.atan2(bp, ap))
        return deg + 360.0 if deg < 0.0 else deg

    h1p = hue_prime(a1p, b1)
    h2p = hue_prime(a2p, b2)

    dl_p = l2 - l1
    dc_p = c2p - c1p

    if c1p * c2p == 0.0:
        dh_p = 0.0
    else:
        diff = h2p - h1p
        if abs(diff) <= 180.0:
            dh_p = diff
        elif diff > 180.0:
            dh_p = diff - 360.0
        else:
            dh_p = diff + 360.0

    d_big_h_p = 2.0 * math.sqrt(c1p * c2p) * math.sin(math.radians(dh_p / 2.0))

    l_bar_p = 0.5 * (l1 + l2)
    c_bar_p = 0.5 * (c1p + c2p)

    if c1p * c2p == 0.0:
        h_bar_p = h1p + h2p
    elif abs(h1p - h2p) <= 180.0:
        h_bar_p = 0.5 * (h1p + h2p)
    elif h1p + h2p < 360.0:
        h_bar_p = 0.5 * (h1p + h2p + 360.0)
    else:
        h_bar_p = 0.5 * (h1p + h2p - 360.0)

    t = (
        1.0
        - 0.17 * math.cos(math.radians(h_bar_p - 30.0))
        + 0.24 * math.cos(math.radians(2.0 * h_bar_p))
        + 0.32 * math.cos(math.radians(3.0 * h_bar_p + 6.0))
        - 0.20 * math.cos(math.radians(4.0 * h_bar_p - 63.0))
    )
    delta_theta = 30.0 * math.exp(-(((h_bar_p - 275.0) / 25.0) ** 2))
    c_bar_p7 = c_bar_p ** 7
    r_c = 2.0 * math.sqrt(c_bar_p7 / (c_bar_p7 + 25.0 ** 7))
    l_diff = (l_bar_p - 50.0) ** 2
    s_l = 1.0 + (0.015 * l_diff) / math.sqrt(20.0 + l_diff)
    s_c = 1.0 + 0.045 * c_bar_p
    s_h = 1.0 + 0.015 * c_bar_p * t
    r_t = -math.sin(math.radians(2.0 * delta_theta)) * r_c

    return math.sqrt(
        (dl_p / s_l) ** 2
        + (dc_p / s_c) ** 2
        + (d_big_h_p / s_h) ** 2
        + r_t * (dc_p / s_c) * (d_big_h_p / s_h)
    )


def check_tokens(tokens_path: Path, verbose: bool = False) -> int:
    css_text = tokens_path.read_text(encoding="utf-8")
    themes = parse_theme_blocks(css_text)

    failures: list[str] = []

    if not themes["light"]:
        failures.append("Missing light theme block (:root[data-theme=\"light\"]).")
    if not themes["dark"]:
        failures.append("Missing dark theme block (:root[data-theme=\"dark\"]).")
    if themes["dark"] != themes["dark-media"]:
        missing_in_media = sorted(set(themes["dark"]) - set(themes["dark-media"]))
        extra_in_media = sorted(set(themes["dark-media"]) - set(themes["dark"]))
        mismatched = sorted(
            k
            for k in set(themes["dark"]) & set(themes["dark-media"])
            if themes["dark"][k] != themes["dark-media"][k]
        )
        failures.append(
            "Dark theme mismatch between [data-theme=\"dark\"] and "
            "@media (prefers-color-scheme: dark): "
            f"missing={missing_in_media}, extra={extra_in_media}, differing={mismatched}"
        )

    summary_lines: list[str] = []

    for theme_name in ("light", "dark"):
        palette = themes[theme_name]
        lowest_by_cat: dict[str, tuple[float, str, str, str]] = {}

        for label, fg_tok, bg_tok, min_ratio, category in CONTRAST_PAIRS:
            if fg_tok not in palette:
                failures.append(f"[{theme_name}] Missing token {fg_tok} (for '{label}')")
                continue
            if bg_tok not in palette:
                failures.append(f"[{theme_name}] Missing token {bg_tok} (for '{label}')")
                continue

            fg_hex = palette[fg_tok]
            bg_hex = palette[bg_tok]
            ratio = contrast_ratio(fg_hex, bg_hex)

            if category not in lowest_by_cat or ratio < lowest_by_cat[category][0]:
                lowest_by_cat[category] = (ratio, label, fg_tok, bg_tok)

            if verbose:
                status = "PASS" if ratio >= min_ratio else "FAIL"
                print(
                    f"[{theme_name}] {status} {ratio:5.2f}:1 (min {min_ratio:.1f}:1) "
                    f"{label}: {fg_tok} ({fg_hex}) on {bg_tok} ({bg_hex})"
                )

            if ratio < min_ratio:
                failures.append(
                    f"[{theme_name}] FAIL {label}: {fg_tok} ({fg_hex}) on "
                    f"{bg_tok} ({bg_hex}) = {ratio:.2f}:1 (required >= {min_ratio:.1f}:1)"
                )

        # Chart CVD adjacency checks
        missing_chart = [t for t in CHART_TOKENS if t not in palette]
        if missing_chart:
            failures.append(f"[{theme_name}] Missing chart tokens: {missing_chart}")
            continue

        chart_hexes = [palette[t] for t in CHART_TOKENS]
        chart_lin = [
            tuple(srgb_to_linear(c) for c in hex_to_srgb(h)) for h in chart_hexes
        ]

        cvd_mins: list[str] = []
        for mode in ("normal", "deuteranopia", "protanopia", "tritanopia"):
            labs = [
                linear_rgb_to_lab(simulate_cvd_linear(rgb, mode)) for rgb in chart_lin
            ]
            min_de = float("inf")
            min_desc = ""
            count = len(CHART_TOKENS)
            for idx in range(count):
                nxt = (idx + 1) % count
                de = delta_e_2000(labs[idx], labs[nxt])
                pair_name = f"{CHART_TOKENS[idx]} ({chart_hexes[idx]}) vs {CHART_TOKENS[nxt]} ({chart_hexes[nxt]})"
                if de < min_de:
                    min_de = de
                    min_desc = f"{CHART_TOKENS[idx]}/{CHART_TOKENS[nxt]}"
                if de < CVD_MIN_DELTA_E00:
                    failures.append(
                        f"[{theme_name}] FAIL CVD ({mode}) adjacent chart colors too close: "
                        f"{pair_name} = Delta E 00 {de:.2f} (required >= {CVD_MIN_DELTA_E00:.1f})"
                    )
            cvd_mins.append(f"{mode}={min_de:.2f} ({min_desc})")

        parts = [f"theme={theme_name}"]
        for cat in ("text", "control", "chart"):
            if cat in lowest_by_cat:
                r, lbl, ft, bt = lowest_by_cat[cat]
                parts.append(f"lowest_{cat}={r:.2f}:1 ({ft} on {bt})")
        summary_lines.append(" | ".join(parts))
        summary_lines.append(
            f"  CVD min adjacent Delta E 00 (Machado 2009 severe, threshold >= {CVD_MIN_DELTA_E00:.1f}): "
            + ", ".join(cvd_mins)
        )

    for line in summary_lines:
        print(line)

    if failures:
        print(f"\nContrast/CVD check FAILED ({len(failures)} issue(s)):", file=sys.stderr)
        for item in failures:
            print(f"  - {item}", file=sys.stderr)
        return 1

    total_pairs = len(CONTRAST_PAIRS) * 2
    total_cvd = len(CHART_TOKENS) * 4 * 2
    print(
        f"\nOK: {total_pairs} contrast pairs and {total_cvd} adjacent CVD checks passed."
    )
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "tokens",
        nargs="?",
        type=Path,
        default=DEFAULT_TOKENS_PATH,
        help="Path to tokens.css (default: app/ui/src/styles/tokens.css)",
    )
    parser.add_argument(
        "--verbose",
        action="store_true",
        help="Print every measured contrast pair",
    )
    args = parser.parse_args()
    return check_tokens(args.tokens, verbose=args.verbose)


if __name__ == "__main__":
    sys.exit(main())
