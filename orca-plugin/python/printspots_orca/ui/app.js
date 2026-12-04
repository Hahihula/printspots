(function () {
  "use strict";

  const $ = (id) => document.getElementById(id);
  const fields = Array.from(document.querySelectorAll("[data-key]"));
  const calFields = Array.from(document.querySelectorAll("[data-cal]"));
  const STAGES = {
    dithering: "Matching the image to the palette…",
    cleaning: "Removing details too small to print…",
    meshing: "Building the model…",
    pads: "Adding plate pads…",
  };
  const SETTINGS_DELAY_MS = 400;

  let canSend = false;
  let settingsTimer = null;

  function send(message) {
    orca.postMessage(message);
  }

  function readFile(file, asText) {
    return new Promise((resolve, reject) => {
      const reader = new FileReader();
      reader.onload = () => resolve(reader.result);
      reader.onerror = () => reject(reader.error);
      if (asText) reader.readAsText(file);
      else reader.readAsDataURL(file);
    });
  }

  function loadImage(src) {
    return new Promise((resolve, reject) => {
      const image = new Image();
      image.onload = () => resolve(image);
      image.onerror = () => reject(new Error("the file is not an image this view can open"));
      image.src = src;
    });
  }

  const IMAGE_FILE = /\.(png|jpe?g|webp|bmp)$/i;
  const PALETTE_FILE = /\.(ron|toml)$/i;

  // File choosers do not always enforce `accept`, so check the name before reading the file.
  function chosenFile(event, pattern, expected) {
    const file = event.target.files[0];
    event.target.value = "";
    if (!file) return null;
    if (!pattern.test(file.name)) {
      setStatus(`${file.name} is not ${expected}.`, { error: true });
      return null;
    }
    const label = document.querySelector(`.file-name[data-for="${event.target.id}"]`);
    if (label) label.textContent = file.name;
    return file;
  }

  function setStatus(text, { busy = false, error = false } = {}) {
    $("status").textContent = text;
    $("status").classList.toggle("error", error);
    $("cancel").hidden = !busy;
  }

  function chip(color) {
    return `<span class="chip" style="background:${color}"></span>`;
  }

  // --- Tabs -------------------------------------------------------------------------------

  for (const tab of document.querySelectorAll("[data-tab]")) {
    tab.addEventListener("click", () => showTab(tab.dataset.tab));
  }

  function showTab(name) {
    for (const tab of document.querySelectorAll("[data-tab]")) {
      tab.classList.toggle("active", tab.dataset.tab === name);
    }
    $("view-create").hidden = name !== "create";
    $("view-calibrate").hidden = name !== "calibrate";
    if (name === "calibrate") requestAnimationFrame(cal.draw);
  }

  // --- Create: image, palette and settings ------------------------------------------------

  function showImage(id, src) {
    $(id).src = src;
    $(id + "-frame").classList.add("has-image");
  }

  function invalidateModel() {
    $("create").disabled = true;
    clearModel();
  }

  function clearModel() {
    $("path").hidden = true;
    $("path").value = "";
    $("send").disabled = true;
    $("model-notes").hidden = true;
  }

  function collectSettings() {
    const values = {};
    for (const field of fields) {
      if (field.type === "checkbox") values[field.dataset.key] = field.checked;
      else if (field.value !== "") values[field.dataset.key] = Number(field.value);
    }
    return values;
  }

  $("image").addEventListener("change", async (event) => {
    const file = chosenFile(event, IMAGE_FILE, "an image (PNG, JPEG, WebP or BMP)");
    if (!file) return;
    try {
      const url = await readFile(file, false);
      showImage("original", url);
      invalidateModel();
      send({ type: "image", name: file.name, data: url.slice(url.indexOf(",") + 1) });
    } catch (error) {
      setStatus(`Could not read ${file.name}: ${error}`, { error: true });
    }
  });

  $("palette").addEventListener("change", async (event) => {
    const file = chosenFile(event, PALETTE_FILE, "a palette file (.ron)");
    if (!file) return;
    try {
      const text = await readFile(file, true);
      invalidateModel();
      send({ type: "palette", name: file.name, text });
    } catch (error) {
      setStatus(`Could not read ${file.name}: ${error}`, { error: true });
    }
  });

  $("palette-select").addEventListener("change", (event) => {
    invalidateModel();
    send({ type: "palette_select", name: event.target.value });
  });

  for (const field of fields) {
    field.addEventListener(field.type === "checkbox" ? "change" : "input", () => {
      invalidateModel();
      clearTimeout(settingsTimer);
      settingsTimer = setTimeout(() => send({ type: "settings", values: collectSettings() }), SETTINGS_DELAY_MS);
    });
  }

  $("create").addEventListener("click", () => send({ type: "create" }));

  // Shown when the plugin refuses to build from an uncalibrated palette without confirmation.
  function closeConfirm() {
    $("confirm").hidden = true;
    $("create").focus();
  }
  $("confirm-ok").addEventListener("click", () => {
    closeConfirm();
    send({ type: "create", confirm_uncalibrated: true });
  });
  $("confirm-cancel").addEventListener("click", closeConfirm);
  $("confirm-calibrate").addEventListener("click", () => {
    closeConfirm();
    showTab("calibrate");
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape" && !$("confirm").hidden) closeConfirm();
  });
  $("send").addEventListener("click", () => send({ type: "send" }));
  $("cancel").addEventListener("click", () => send({ type: "cancel" }));
  $("path").addEventListener("focus", () => $("path").select());

  // --- Calibrate: the calibration print ---------------------------------------------------

  function collectCalibration() {
    const values = {};
    for (const field of calFields) {
      values[field.dataset.cal] = field.type === "color" ? field.value : Number(field.value);
    }
    return values;
  }

  $("cal-create").addEventListener("click", () => {
    $("cal-send").disabled = true;
    send({ type: "calibration", values: collectCalibration() });
  });
  $("cal-send").addEventListener("click", () => send({ type: "send", path: $("cal-path").value }));
  $("cal-path").addEventListener("focus", () => $("cal-path").select());

  for (const field of calFields) {
    field.addEventListener("input", () => {
      if (field.dataset.cal === "max_layers") cal.resetGridSize();
      cal.draw();
    });
  }

  // --- Calibrate: the photo and its grid --------------------------------------------------

  const cal = (function () {
    const canvas = $("cal-canvas");
    const context = canvas.getContext("2d");
    const SIMILARITY_THRESHOLD = 15;
    const HANDLE_PX = 10;

    let source = null; // The photo as loaded.
    let image = null; // The photo after rotation, flips and white balance.
    let pixels = null; // `image` as ImageData, for sampling.
    let rotation = 0;
    let flipH = false;
    let flipV = false;
    let wb = { r: 1, g: 1, b: 1 };
    let grid = null; // In image pixels: { x, y, w, h }.
    let colors = {}; // Layer count -> [r, g, b].
    let selected = null;
    let mode = null; // null, "white" or "eyedropper".
    let drag = null;
    let view = { scale: 1, x: 0, y: 0 };

    function maxLayers() {
      return Math.max(1, Number(document.querySelector('[data-cal="max_layers"]').value) || 1);
    }

    function resetGridSize() {
      const size = Math.ceil(Math.sqrt(maxLayers() + 1));
      $("cal-cols").value = size;
      $("cal-rows").value = size;
    }

    function cols() {
      return Math.max(1, Number($("cal-cols").value) || 1);
    }

    function rows() {
      return Math.max(1, Number($("cal-rows").value) || 1);
    }

    // Rotation and flips, then white balance, into an offscreen canvas.
    function transformed(applyWhiteBalance) {
      const out = document.createElement("canvas");
      const quarter = rotation % 180 !== 0;
      out.width = quarter ? source.height : source.width;
      out.height = quarter ? source.width : source.height;
      const ctx = out.getContext("2d");
      ctx.translate(out.width / 2, out.height / 2);
      ctx.rotate((rotation * Math.PI) / 180);
      ctx.scale(flipH ? -1 : 1, flipV ? -1 : 1);
      ctx.drawImage(source, -source.width / 2, -source.height / 2);
      ctx.setTransform(1, 0, 0, 1, 0, 0);
      const data = ctx.getImageData(0, 0, out.width, out.height);
      if (applyWhiteBalance) {
        const d = data.data;
        for (let i = 0; i < d.length; i += 4) {
          d[i] = Math.min(255, d[i] * wb.r);
          d[i + 1] = Math.min(255, d[i + 1] * wb.g);
          d[i + 2] = Math.min(255, d[i + 2] * wb.b);
        }
        ctx.putImageData(data, 0, 0);
      }
      return { canvas: out, data };
    }

    function process() {
      if (!source) return;
      const previous = image ? [image.width, image.height] : null;
      const result = transformed(true);
      image = result.canvas;
      pixels = result.data;
      if (!grid || !previous || previous[0] !== image.width || previous[1] !== image.height) {
        const inset = 0.05;
        grid = { x: image.width * inset, y: image.height * inset, w: image.width * (1 - 2 * inset), h: image.height * (1 - 2 * inset) };
      }
      draw();
    }

    // The 99.5th percentile of each channel becomes white.
    function autoWhiteBalance() {
      if (!source) return;
      const d = transformed(false).data.data;
      const step = Math.max(4, Math.floor(d.length / (20000 * 4)) * 4);
      const channels = [[], [], []];
      for (let i = 0; i < d.length; i += step) {
        channels[0].push(d[i]);
        channels[1].push(d[i + 1]);
        channels[2].push(d[i + 2]);
      }
      const reference = channels.map((values) => {
        values.sort((a, b) => a - b);
        return values[Math.floor(values.length * 0.995)] || 255;
      });
      wb = { r: 255 / Math.max(1, reference[0]), g: 255 / Math.max(1, reference[1]), b: 255 / Math.max(1, reference[2]) };
      process();
    }

    function averageColor(x0, y0, x1, y1) {
      const left = Math.max(0, Math.floor(x0));
      const top = Math.max(0, Math.floor(y0));
      const right = Math.min(pixels.width, Math.ceil(x1));
      const bottom = Math.min(pixels.height, Math.ceil(y1));
      let r = 0, g = 0, b = 0, count = 0;
      for (let y = top; y < bottom; y++) {
        for (let x = left; x < right; x++) {
          const i = (y * pixels.width + x) * 4;
          r += pixels.data[i];
          g += pixels.data[i + 1];
          b += pixels.data[i + 2];
          count++;
        }
      }
      if (count === 0) return null;
      return [Math.round(r / count), Math.round(g / count), Math.round(b / count)];
    }

    function cellRect(layer) {
      const col = layer % cols();
      const row = Math.floor(layer / cols());
      const w = grid.w / cols();
      const h = grid.h / rows();
      return { x: grid.x + col * w, y: grid.y + row * h, w, h };
    }

    function cellCount() {
      return Math.min(maxLayers() + 1, cols() * rows());
    }

    // The middle half of a square, away from its edges and shadows.
    function sample(layer) {
      const c = cellRect(layer);
      return averageColor(c.x + c.w / 4, c.y + c.h / 4, c.x + (3 * c.w) / 4, c.y + (3 * c.h) / 4);
    }

    function difference(a, b) {
      const rMean = (a[0] + b[0]) / 2;
      const dr = a[0] - b[0], dg = a[1] - b[1], db = a[2] - b[2];
      return Math.sqrt((2 + rMean / 256) * dr * dr + 4 * dg * dg + (2 + (255 - rMean) / 256) * db * db);
    }

    function pickAll() {
      if (!pixels) return;
      colors = {};
      for (let layer = 0; layer < cellCount(); layer++) {
        const color = sample(layer);
        if (color) colors[layer] = color;
      }
      const layers = Object.keys(colors).map(Number).sort((a, b) => a - b);
      const removed = new Set();
      // Past saturation, more top layers no longer change the color.
      if ($("cal-stop").checked && layers.length > 1) {
        const last = colors[layers[layers.length - 1]];
        const saturated = layers.find((layer) => difference(colors[layer], last) < SIMILARITY_THRESHOLD);
        for (const layer of layers) if (layer > saturated) removed.add(layer);
      }
      if ($("cal-skip-similar").checked) {
        let kept = null;
        for (const layer of layers) {
          if (removed.has(layer)) continue;
          if (kept !== null && difference(colors[kept], colors[layer]) < SIMILARITY_THRESHOLD) removed.add(layer);
          else kept = layer;
        }
      }
      for (const layer of removed) delete colors[layer];
      const count = Object.keys(colors).length;
      setStatus(removed.size ? `Picked ${count} colors. Skipped ${removed.size} steps that add nothing new.` : `Picked ${count} colors.`);
      changed();
    }

    function changed() {
      renderSwatches();
      draw();
      $("cal-save").disabled = Object.keys(colors).length < 2;
    }

    function renderSwatches() {
      const buttons = [];
      for (let layer = 0; layer <= maxLayers(); layer++) {
        const button = document.createElement("button");
        button.type = "button";
        button.title = colors[layer] ? `${layer} layers: rgb(${colors[layer].join(", ")})` : `${layer} layers: not picked`;
        button.style.background = colors[layer] ? `rgb(${colors[layer].join(",")})` : "transparent";
        button.classList.toggle("selected", layer === selected);
        button.innerHTML = `<span>${layer}</span>`;
        button.addEventListener("click", () => {
          selected = layer;
          changed();
        });
        buttons.push(button);
      }
      $("cal-swatches").replaceChildren(...buttons);
    }

    function draw() {
      const stage = $("cal-stage");
      canvas.width = stage.clientWidth;
      canvas.height = stage.clientHeight;
      context.clearRect(0, 0, canvas.width, canvas.height);
      $("cal-placeholder").hidden = Boolean(image);
      if (!image) return;

      const scale = Math.min(canvas.width / image.width, canvas.height / image.height);
      view = { scale, x: (canvas.width - image.width * scale) / 2, y: (canvas.height - image.height * scale) / 2 };
      context.drawImage(image, view.x, view.y, image.width * scale, image.height * scale);
      if (mode) return; // Keep the photo clear while picking a pixel.

      context.font = "11px sans-serif";
      for (let layer = 0; layer < cellCount(); layer++) {
        const c = toScreenRect(cellRect(layer));
        context.lineWidth = layer === selected ? 3 : 1.5;
        context.strokeStyle = layer === selected ? "#ffb000" : colors[layer] ? "#3fb950" : "rgba(80, 140, 255, 0.9)";
        context.strokeRect(c.x, c.y, c.w, c.h);
        context.fillStyle = "rgba(0, 0, 0, 0.65)";
        context.fillRect(c.x + 2, c.y + 2, 20, 14);
        context.fillStyle = "#fff";
        context.fillText(String(layer), c.x + 5, c.y + 13);
      }
      context.fillStyle = "#ffb000";
      for (const [x, y] of corners(toScreenRect(grid))) {
        context.fillRect(x - HANDLE_PX / 2, y - HANDLE_PX / 2, HANDLE_PX, HANDLE_PX);
      }
    }

    function toScreenRect(r) {
      return { x: view.x + r.x * view.scale, y: view.y + r.y * view.scale, w: r.w * view.scale, h: r.h * view.scale };
    }

    function corners(r) {
      return [[r.x, r.y], [r.x + r.w, r.y], [r.x, r.y + r.h], [r.x + r.w, r.y + r.h]];
    }

    function toImage(event) {
      const box = canvas.getBoundingClientRect();
      return { x: (event.clientX - box.left - view.x) / view.scale, y: (event.clientY - box.top - view.y) / view.scale };
    }

    function inside(point, r) {
      return point.x >= r.x && point.x <= r.x + r.w && point.y >= r.y && point.y <= r.y + r.h;
    }

    function setMode(next) {
      mode = next;
      canvas.classList.toggle("picking", Boolean(mode));
      if (mode === "white") setStatus("Click a spot in the photo that should be white.");
      if (mode === "eyedropper") setStatus(`Click the photo to set the color of step ${selected}.`);
      draw();
    }

    canvas.addEventListener("mousedown", (event) => {
      if (!image) return;
      const point = toImage(event);
      if (mode) {
        const radius = 3;
        const color = averageColor(point.x - radius, point.y - radius, point.x + radius, point.y + radius);
        if (color && mode === "white") {
          // Scale on top of the current balance, so this spot becomes white.
          wb = { r: wb.r * (255 / Math.max(1, color[0])), g: wb.g * (255 / Math.max(1, color[1])), b: wb.b * (255 / Math.max(1, color[2])) };
          setMode(null);
          process();
          setStatus("White balance set.");
        } else if (color && mode === "eyedropper") {
          colors[selected] = color;
          setMode(null);
          changed();
        }
        return;
      }
      const handle = corners(grid).findIndex(([x, y]) => Math.hypot(x - point.x, y - point.y) * view.scale <= HANDLE_PX);
      if (handle >= 0) drag = { kind: "resize", handle, start: point, grid: { ...grid }, moved: false };
      else if (inside(point, grid)) drag = { kind: "move", start: point, grid: { ...grid }, moved: false };
    });

    window.addEventListener("mousemove", (event) => {
      if (!drag) return;
      const point = toImage(event);
      const dx = point.x - drag.start.x;
      const dy = point.y - drag.start.y;
      if (Math.hypot(dx, dy) * view.scale > 3) drag.moved = true;
      if (!drag.moved) return;
      const g = drag.grid;
      if (drag.kind === "move") {
        grid = { ...g, x: g.x + dx, y: g.y + dy };
      } else {
        const left = drag.handle % 2 === 0;
        const topEdge = drag.handle < 2;
        const x0 = left ? g.x + dx : g.x;
        const x1 = left ? g.x + g.w : g.x + g.w + dx;
        const y0 = topEdge ? g.y + dy : g.y;
        const y1 = topEdge ? g.y + g.h : g.y + g.h + dy;
        grid = { x: Math.min(x0, x1), y: Math.min(y0, y1), w: Math.max(10, Math.abs(x1 - x0)), h: Math.max(10, Math.abs(y1 - y0)) };
      }
      draw();
    });

    window.addEventListener("mouseup", (event) => {
      if (!drag) return;
      const wasClick = !drag.moved;
      drag = null;
      if (!wasClick) return;
      const point = toImage(event);
      for (let layer = 0; layer < cellCount(); layer++) {
        if (inside(point, cellRect(layer))) {
          selected = layer;
          const color = sample(layer);
          if (color) colors[layer] = color;
          changed();
          return;
        }
      }
    });

    window.addEventListener("resize", draw);

    $("cal-photo").addEventListener("change", async (event) => {
      const file = chosenFile(event, IMAGE_FILE, "a photo (PNG, JPEG, WebP or BMP)");
      if (!file) return;
      try {
        source = await loadImage(await readFile(file, false));
        rotation = 0;
        flipH = false;
        flipV = false;
        grid = null;
        colors = {};
        selected = null;
        image = null;
        autoWhiteBalance();
        changed();
        setStatus("Photo loaded and white balanced. Now place the grid over the squares.");
      } catch (error) {
        setStatus(`Could not open ${file.name}: ${error.message || error}`, { error: true });
      }
    });

    const transform = (change) => () => {
      if (!source) return;
      change();
      grid = null;
      process();
    };
    $("cal-rotate-left").addEventListener("click", transform(() => (rotation = (rotation + 270) % 360)));
    $("cal-rotate-right").addEventListener("click", transform(() => (rotation = (rotation + 90) % 360)));
    $("cal-flip-h").addEventListener("click", transform(() => (flipH = !flipH)));
    $("cal-flip-v").addEventListener("click", transform(() => (flipV = !flipV)));
    $("cal-auto-wb").addEventListener("click", autoWhiteBalance);
    $("cal-pick-white").addEventListener("click", () => source && setMode(mode === "white" ? null : "white"));
    $("cal-reset").addEventListener("click", transform(() => {
      rotation = 0;
      flipH = false;
      flipV = false;
      wb = { r: 1, g: 1, b: 1 };
    }));
    $("cal-cols").addEventListener("input", draw);
    $("cal-rows").addEventListener("input", draw);
    $("cal-auto-pick").addEventListener("click", pickAll);
    $("cal-clear").addEventListener("click", () => {
      colors = {};
      changed();
    });
    $("cal-eyedropper").addEventListener("click", () => {
      if (!source) return;
      if (selected === null) {
        setStatus("Select a step first, by clicking its square or swatch.", { error: true });
        return;
      }
      setMode(mode === "eyedropper" ? null : "eyedropper");
    });

    $("cal-save").addEventListener("click", () => {
      const name = $("cal-name").value.trim();
      if (!name) {
        setStatus("Name the palette before saving it.", { error: true });
        $("cal-name").focus();
        return;
      }
      const layers = Object.keys(colors).map(Number).sort((a, b) => a - b);
      const values = collectCalibration();
      send({
        type: "palette_save",
        name,
        colors: layers.map((layer) => colors[layer]),
        layer_counts: layers,
        layer_thickness_mm: values.layer_thickness_mm,
        base_color: values.base_color,
        top_color: values.top_color,
      });
    });

    return { draw, resetGridSize, renderSwatches };
  })();

  // --- Messages from the plugin -----------------------------------------------------------

  const handlers = {
    init(message) {
      canSend = message.can_send;
      for (const field of fields) {
        const value = message.defaults[field.dataset.key];
        if (field.type === "checkbox") field.checked = Boolean(value);
        else field.value = value ?? "";
      }
      for (const field of calFields) {
        const value = message.calibration[field.dataset.cal];
        field.value = field.type === "color" ? String(value).toLowerCase() : value;
      }
      cal.resetGridSize();
      cal.renderSwatches();
    },

    palettes(message) {
      const select = $("palette-select");
      const options = [new Option("Uncalibrated", "")].concat(message.names.map((name) => new Option(name, name)));
      select.replaceChildren(...options);
      select.value = message.selected || "";
    },

    palette(message) {
      $("palette-select").value = message.name || "";
      $("warning").hidden = message.calibrated;
      $("swatches").replaceChildren(
        ...message.colors.map(([r, g, b]) => {
          const swatch = document.createElement("span");
          swatch.style.background = `rgb(${r}, ${g}, ${b})`;
          return swatch;
        })
      );

      const filaments = $("filaments");
      if (message.base_color && message.top_color) {
        filaments.innerHTML = `Filament 1 (base)${chip(message.base_color)} Filament 2 (top)${chip(message.top_color)}`;
        filaments.hidden = false;
      } else {
        filaments.hidden = true;
      }

      // A palette is only valid at the layer thickness it was calibrated with.
      const thickness = $("layer-thickness");
      const note = $("palette-note");
      if (message.layer_thickness_mm != null) {
        thickness.value = Math.round(message.layer_thickness_mm * 1000) / 1000;
        thickness.disabled = true;
        note.textContent = `${message.max_layers} steps, calibrated with ${thickness.value} mm layers, so the image prints with them.`;
        note.hidden = false;
      } else {
        thickness.disabled = false;
        note.textContent = "This palette does not record its layer thickness. Set Image layer thickness to the value its calibration print used.";
        note.hidden = !message.calibrated;
      }
    },

    progress(message) {
      setStatus(STAGES[message.stage] || "Working…", { busy: true });
    },

    preview(message) {
      showImage("preview", `data:image/png;base64,${message.png}`);
      const [width, height] = message.size_mm;
      $("dims").textContent = `${width.toFixed(1)} × ${height.toFixed(1)} mm, ${message.width} × ${message.height} pixels`;
      $("create").disabled = false;
      clearModel();
      setStatus("Preview ready. Each square is one printed pixel.");
    },

    created(message) {
      $("path").value = message.path;
      $("path").hidden = false;
      $("send").disabled = !canSend;
      $("model-notes").textContent = message.notes.join(" ");
      $("model-notes").hidden = message.notes.length === 0;
      const layers = `Image layers ${message.layer_thickness_mm} mm, 100% infill.`;
      setStatus(canSend ? `Model created. ${layers}` : `Model created. ${layers} Open it in OrcaSlicer with File > Import.`);
    },

    calibration_created(message) {
      $("cal-path").value = message.path;
      $("cal-path").hidden = false;
      $("cal-send").disabled = !canSend;
      const next = canSend ? "Send it to the plate and print it." : "Open it in OrcaSlicer with File > Import and print it.";
      setStatus(`Calibration print created. ${next} ${message.notes.join(" ")}`.trim());
    },

    confirm_uncalibrated() {
      $("confirm").hidden = false;
      $("confirm-cancel").focus();
    },

    sent() {
      setStatus("Sent to the plate.");
    },

    send_failed(message) {
      setStatus(`Could not send to the plate (${message.message}). Open the file with File > Import.`, { error: true });
    },

    idle(message) {
      $("cancel").hidden = true;
      if (message.cancelled) setStatus("Cancelled.");
    },

    error(message) {
      setStatus(message.message, { error: true });
    },
  };

  // After saving a calibrated palette, go and use it.
  const showPalette = handlers.palette;
  handlers.palette = (message) => {
    showPalette(message);
    if (message.calibrated && !$("view-calibrate").hidden && message.name === safeName($("cal-name").value)) {
      setStatus(`Palette "${message.name}" saved and selected.`);
      showTab("create");
    }
  };

  function safeName(name) {
    // The same rule as safe_name() in session.py.
    return name.trim().replace(/[^A-Za-z0-9._-]+/g, "_").replace(/^[._]+|[._]+$/g, "").slice(0, 60);
  }

  orca.onMessage((message) => {
    const handler = message && handlers[message.type];
    if (handler) handler(message);
  });

  send({ type: "ready" });
})();
