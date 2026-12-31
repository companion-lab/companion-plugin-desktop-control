import {
  useEffect,
  useMemo,
  useState,
  type ChangeEvent,
  type MouseEvent as ReactMouseEvent,
} from "react";
import type { CSSProperties } from "react";
import type { PluginContext } from "@companion-lab/plugin";
import { api } from "./api";
import type { DisplayInfo, OcrImageMatch, OcrImageResult } from "./types";

const row: CSSProperties = {
  display: "flex",
  alignItems: "center",
  justifyContent: "space-between",
  gap: 12,
  padding: "10px 0",
  borderBottom: "1px solid rgba(127,127,127,0.18)",
};

const label: CSSProperties = {
  display: "flex",
  flexDirection: "column",
  gap: 2,
  minWidth: 0,
};

const hint: CSSProperties = { opacity: 0.65, fontSize: 12 };
const h2: CSSProperties = { fontSize: 14, fontWeight: 600, margin: "0 0 6px" };

type CursorMarker = {
  nx: number;
  ny: number;
  label: string;
  tone?: "target" | "cursor";
};

const clamp01 = (value: number) => Math.min(1, Math.max(0, value));

export function OcrTestTab({ ctx }: { ctx: PluginContext }) {
  const [imageBase64, setImageBase64] = useState<string | null>(null);
  const [fileName, setFileName] = useState("");
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState("");
  const [moveMessage, setMoveMessage] = useState("");
  const [result, setResult] = useState<OcrImageResult | null>(null);
  const [displays, setDisplays] = useState<DisplayInfo[]>([]);
  const [displayId, setDisplayId] = useState<number | undefined>(undefined);
  const [movingIndex, setMovingIndex] = useState<number | null>(null);
  const [manualBusy, setManualBusy] = useState<"move" | "click" | null>(null);
  const [cursorMarker, setCursorMarker] = useState<CursorMarker | null>(null);

  useEffect(() => {
    let alive = true;
    api
      .listDisplays(ctx)
      .then((res) => {
        if (!alive) return;
        const list = res.displays ?? [];
        setDisplays(list);
        const primary = list.find((d) => d.primary) ?? list[0];
        if (primary) setDisplayId(primary.id);
      })
      .catch(() => {
        if (alive) setDisplays([]);
      });
    return () => {
      alive = false;
    };
  }, [ctx]);

  function onFileChange(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    if (!file) return;
    setError("");
    setMoveMessage("");
    setResult(null);
    setCursorMarker(null);
    setFileName(file.name);

    const reader = new FileReader();
    reader.onload = () => {
      setImageBase64(typeof reader.result === "string" ? reader.result : null);
    };
    reader.onerror = () => setError("Could not read the selected image.");
    reader.readAsDataURL(file);
  }

  async function runOcr() {
    if (!imageBase64) {
      setError("Choose an image first.");
      return;
    }
    setLoading(true);
    setError("");
    setMoveMessage("");
    setResult(null);
    setCursorMarker(null);
    try {
      const res = await api.ocrImage(ctx, {
        image_base64: imageBase64,
        query: query.trim(),
        display_id: displayId,
      });
      setResult(res);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  async function performPoint(
    action: "move" | "click",
    nx: number,
    ny: number,
    index?: number,
  ) {
    if (index !== undefined) setMovingIndex(index);
    setManualBusy(action);
    setError("");
    setMoveMessage("");
    try {
      const res =
        action === "move"
          ? await api.moveMouse(ctx, {
              nx,
              ny,
              display_id: displayId,
              duration_ms: 400,
            })
          : await api.clickMouse(ctx, { nx, ny, display_id: displayId, clicks: 1 });

      const point =
        res.moved_to?.join(", ") ||
        res.at?.join(", ") ||
        `${nx.toFixed(3)}, ${ny.toFixed(3)}`;
      setMoveMessage(action === "move" ? `Cursor moved to ${point}.` : `Clicked at ${point}.`);

      let markerX = nx;
      let markerY = ny;
      let label =
        action === "move"
          ? `Target ${nx.toFixed(3)}, ${ny.toFixed(3)}`
          : `Click ${nx.toFixed(3)}, ${ny.toFixed(3)}`;

      const cursorX = typeof res.cursor_x === "number" ? res.cursor_x : null;
      const cursorY = typeof res.cursor_y === "number" ? res.cursor_y : null;
      const display =
        displays.find((d) => d.id === displayId) ??
        displays.find((d) => d.primary) ??
        displays[0];

      if (
        cursorX !== null &&
        cursorY !== null &&
        display &&
        display.width > 0 &&
        display.height > 0
      ) {
        const mappedX = (cursorX - display.x) / display.width;
        const mappedY = (cursorY - display.y) / display.height;
        if (Number.isFinite(mappedX) && Number.isFinite(mappedY)) {
          markerX = clamp01(mappedX);
          markerY = clamp01(mappedY);
          label = `Cursor ${cursorX}, ${cursorY}`;
        }
      }

      setCursorMarker({ nx: markerX, ny: markerY, label, tone: "cursor" });
    } catch (e) {
      setError(String(e));
    } finally {
      if (index !== undefined) setMovingIndex(null);
      setManualBusy(null);
    }
  }

  function onImageClick(event: ReactMouseEvent<HTMLDivElement>) {
    const rect = event.currentTarget.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const nx = clamp01((event.clientX - rect.left) / rect.width);
    const ny = clamp01((event.clientY - rect.top) / rect.height);
    setError("");
    setMoveMessage("");
    setCursorMarker({
      nx,
      ny,
      label: `Image ${nx.toFixed(3)}, ${ny.toFixed(3)}`,
      tone: "target",
    });
  }

  const boxes = useMemo(() => {
    if (!result) return [];
    const [imageWidth, imageHeight] = result.image_size;
    return result.matches.map((match, index) => {
      const [x0, y0, x1, y1] = match.bbox_px;
      return {
        index,
        match,
        left: (x0 / imageWidth) * 100,
        top: (y0 / imageHeight) * 100,
        width: Math.max(0, ((x1 - x0) / imageWidth) * 100),
        height: Math.max(0, ((y1 - y0) / imageHeight) * 100),
      };
    });
  }, [result]);

  const instructionLike = query.trim().split(/\s+/).filter(Boolean).length > 3;
  const markerColor = cursorMarker?.tone === "target" ? "#4aa3ff" : "#00e676";
  const rowBusy = movingIndex !== null || manualBusy !== null;

  return (
    <div style={{ padding: "4px 8px 24px" }}>
      <h2 style={h2}>OCR test</h2>
      <p style={hint}>
        Upload a full-display screenshot, run local OCR, then move or click a match. For icon-only
        controls such as Spotify Play, click the image to mark the button and use “Click marked
        point”. Coordinates are fractions of the selected display; cropped images need explicit
        origin/scale mapping.
      </p>

      <div style={row}>
        <div style={label}>
          <span>Display for cursor actions</span>
          <span style={hint}>Full-display screenshots map to this display.</span>
        </div>
        <select
          value={displayId ?? ""}
          onChange={(e) => setDisplayId(e.target.value ? Number(e.target.value) : undefined)}
        >
          <option value="">Primary display</option>
          {displays.map((d) => (
            <option key={d.id} value={d.id}>
              {d.name} — {d.width}×{d.height}
            </option>
          ))}
        </select>
      </div>

      <div style={row}>
        <div style={label}>
          <span>Image</span>
          <span style={hint}>{fileName || "PNG/JPEG screenshot or other image"}</span>
        </div>
        <input type="file" accept="image/*" onChange={onFileChange} />
      </div>

      <div style={row}>
        <div style={label}>
          <span>Find text</span>
          <span style={hint}>Visible label only, e.g. Connect. Empty returns all OCR lines.</span>
        </div>
        <input
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="Connect"
          style={{ width: 180 }}
        />
      </div>
      {instructionLike && (
        <p style={{ color: "#b8860b", fontSize: 12, margin: "6px 0 0" }}>
          OCR matches on-screen text, not full instructions. For “Click Connect on Cloudflare”,
          enter only <strong>Connect</strong>.
        </p>
      )}

      <div style={{ display: "flex", gap: 8, alignItems: "center", margin: "12px 0" }}>
        <button onClick={runOcr} disabled={loading || !imageBase64}>
          {loading ? "Running OCR…" : "Run OCR"}
        </button>
        {result && <span style={hint}>{result.matches.length} match(es)</span>}
      </div>

      {error && <p style={{ color: "crimson" }}>{error}</p>}
      {moveMessage && <p style={{ color: "seagreen" }}>{moveMessage}</p>}

      {imageBase64 && (
        <div
          style={{
            position: "relative",
            display: "inline-block",
            maxWidth: "100%",
            margin: "8px 0",
            border: "1px solid rgba(127,127,127,0.25)",
            cursor: "crosshair",
          }}
          onClick={onImageClick}
          title="Click to mark a point"
        >
          <img
            src={imageBase64}
            alt={fileName || "Uploaded for OCR"}
            style={{
              display: "block",
              maxWidth: "100%",
              maxHeight: 420,
              width: "auto",
              height: "auto",
            }}
          />
          {boxes.map(({ index, match, left, top, width, height }) => (
            <div
              key={index}
              title={match.text}
              style={{
                position: "absolute",
                left: `${left}%`,
                top: `${top}%`,
                width: `${width}%`,
                height: `${height}%`,
                border: "1px solid rgba(255, 40, 40, 0.9)",
                boxSizing: "border-box",
                pointerEvents: "none",
              }}
            />
          ))}
          {cursorMarker && (
            <div
              style={{
                position: "absolute",
                left: `${cursorMarker.nx * 100}%`,
                top: `${cursorMarker.ny * 100}%`,
                width: 0,
                height: 0,
                pointerEvents: "none",
                zIndex: 2,
              }}
            >
              <div
                style={{
                  position: "absolute",
                  left: -11,
                  top: -11,
                  width: 22,
                  height: 22,
                  border: `2px solid ${markerColor}`,
                  borderRadius: "50%",
                  boxSizing: "border-box",
                  boxShadow: "0 0 0 2px rgba(0,0,0,0.45)",
                }}
              />
              <div
                style={{
                  position: "absolute",
                  left: -11,
                  top: 0,
                  width: 22,
                  height: 1,
                  background: markerColor,
                }}
              />
              <div
                style={{
                  position: "absolute",
                  left: 0,
                  top: -11,
                  width: 1,
                  height: 22,
                  background: markerColor,
                }}
              />
              <span
                style={{
                  position: "absolute",
                  left: 14,
                  top: -10,
                  whiteSpace: "nowrap",
                  fontSize: 11,
                  lineHeight: 1.2,
                  color: markerColor,
                  textShadow: "0 1px 2px #000, 0 0 3px #000",
                }}
              >
                {cursorMarker.label}
              </span>
            </div>
          )}
        </div>
      )}

      {cursorMarker && (
        <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap", margin: "4px 0 10px" }}>
          <button
            disabled={manualBusy !== null}
            onClick={() => performPoint("move", cursorMarker.nx, cursorMarker.ny)}
          >
            {manualBusy === "move" ? "Moving…" : "Move to marked point"}
          </button>
          <button
            disabled={manualBusy !== null}
            onClick={() => performPoint("click", cursorMarker.nx, cursorMarker.ny)}
          >
            {manualBusy === "click" ? "Clicking…" : "Click marked point"}
          </button>
          <span style={hint}>Click the screenshot to reposition the marker.</span>
        </div>
      )}

      {result && (
        <div
          style={{
            maxHeight: 320,
            overflow: "auto",
            fontSize: 12,
            borderTop: "1px solid rgba(127,127,127,0.18)",
          }}
        >
          {result.matches.length === 0 && (
            <p style={hint}>
              No OCR matches. Icon-only buttons such as Play/Pause are often invisible to OCR.
              Click the image to mark the control, then use “Click marked point”; the agent can
              also use Accessibility/click_element.
            </p>
          )}
          {result.matches.map((match, index) => (
            <div key={`${match.bbox_px.join("-")}-${index}`} style={row}>
              <div style={label}>
                <span>{match.text.trim() || "(empty text)"}</span>
                <span style={hint}>
                  {`${(match.nx * 100).toFixed(1)}%, ${(match.ny * 100).toFixed(1)}% · center px ${match.center_px.join(", ")}`}
                </span>
              </div>
              <div style={{ display: "flex", gap: 6 }}>
                <button
                  disabled={rowBusy}
                  onClick={() => performPoint("move", match.nx, match.ny, index)}
                >
                  {movingIndex === index && manualBusy === "move" ? "Moving…" : "Move"}
                </button>
                <button
                  disabled={rowBusy}
                  onClick={() => performPoint("click", match.nx, match.ny, index)}
                >
                  {movingIndex === index && manualBusy === "click" ? "Clicking…" : "Click"}
                </button>
              </div>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
