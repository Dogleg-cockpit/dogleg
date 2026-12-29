import { aurora } from "./aurora";
// Original instrument schematics. The nose is +X and the deck normal is +Y.
export type Point = [number, number, number];
// `plain` has no lines of its own, and two points are nothing but a line.
export type Face = { p: Point[]; tone: number; plain?: boolean };
export function airframe(model: string) {
  if (/aurora.*mk ?(2|ii)/i.test(model)) return aurora();
  const out: Face[] = [];
  const clip = /clipper/i.test(model),
    con = /constellation|andromeda|aquila|taurus|phoenix/i.test(model);
  function shell(
    x: number,
    y: number,
    z: number,
    sections: number[][],
    tone = 0,
  ) {
    const rings = sections.map(([u, w, h, lift = 0, sweep = 0]) =>
      [
        [-0.68, 1],
        [0.68, 1],
        [1, 0.46],
        [1, -0.55],
        [0.62, -1],
        [-0.62, -1],
        [-1, -0.55],
        [-1, 0.46],
      ].map(([a, b]) => [x + u, y + lift + b * h, z + sweep + a * w] as Point),
    );
    out.push({ p: rings[0], tone }, { p: rings[rings.length - 1], tone });
    for (let i = 1; i < rings.length; i++)
      for (let j = 0; j < 8; j++) {
        const k = (j + 1) % 8;
        out.push({
          p: [rings[i - 1][j], rings[i][j], rings[i][k], rings[i - 1][k]],
          tone,
        });
      }
  }
  const box = (
    x: number,
    y: number,
    z: number,
    l: number,
    h: number,
    w: number,
    t = 0,
  ) =>
    shell(
      x,
      y,
      z,
      [
        [-l * 0.5, w, h],
        [l * 0.5, w, h],
      ],
      t,
    );
  function pod(x: number, y: number, z: number, k: number) {
    shell(
      x,
      y,
      z,
      [
        [-21, 3, 3],
        [-16, 5, 5],
        [-9, 5, 5],
        [2, 4, 4],
        [8, 4.3, 4.5],
        [17, 3, 3],
        [21, 1.7, 1.6],
      ].map((a) => a.map((v) => v * k)),
      1,
    );
    for (const i of [-17, -14, -11, 2, 5, 8])
      box(x + i * k, y, z, k, 5.1 * k, 5.1 * k, i === 2 ? 2 : 0);
    box(x - 21 * k, y, z, 1 * k, 3.4 * k, 3.4 * k, 3);
    box(x + 12 * k, y + 3.8 * k, z, 10 * k, 0.38 * k, 1.3 * k, 2);
    box(x + 20 * k, y - 2 * k, z, 18 * k, 0.63 * k, 0.68 * k, 1);
    box(x + 29 * k, y - 2 * k, z, 3 * k, 0.82 * k, 0.9 * k, 2);
  }
  if (con) {
    // RSI Constellation, 62 m long and 27 m wide: two units to the meter.
    // Drawn by hand from its layout, not taken from the game.
    const hull = (sections: number[][], tone = 0) =>
      shell(0, 0, 0, sections, tone);
    // Stern, hold and the long neck, in short pieces so that they sort well.
    hull([
      [-44, 5, 3.6],
      [-41, 7.4, 5.4],
      [-34, 8.6, 6.4],
    ]);
    for (let i = -34; i < 4; i += 7.6)
      hull(
        [
          [i, 8.6, 6.4],
          [i + 0.8, 9.2, 7],
          [i + 6.8, 9.2, 7],
          [i + 7.6, 8.6, 6.4],
        ],
        i > -30 && i < -12 ? 1 : 0,
      );
    hull([
      [4, 8.6, 6.4],
      [11, 6.6, 5.4],
    ]);
    for (let i = 11; i < 38; i += 6.8)
      hull([
        [i, 6, 5],
        [i + 0.7, 6.5, 5.4],
        [i + 6.1, 6.5, 5.4],
        [i + 6.8, 6, 5],
      ]);
    // The bridge: a dark frame below and tall panes that wrap around.
    hull([
      [38, 6.4, 5.2],
      [42, 8, 5.8, -0.2],
      [50, 8, 4.4, -1.8],
      [57, 6, 2.6, -3],
      [61, 3.6, 1.2, -3.6],
    ]);
    const panes = [
      [42.6, 7.6, 3, 3.4],
      [46.6, 7.7, 3.2, 2.9],
      [50.6, 7.4, 3, 1.9],
      [54.4, 6.4, 2.5, 0.6],
      [58, 4.8, 1.6, -1.1],
      [60.6, 3.2, 0.7, -2.4],
    ];
    for (let i = 1; i < panes.length; i++) hull([panes[i - 1], panes[i]], 3);
    box(40.4, 5.8, 0, 3.2, 1, 5.4, 1);
    // Spine, the two manned turrets and the missile racks beside the upper one.
    box(24, 5.9, 0, 24, 0.7, 2.2, 1);
    for (const s of [-1, 1]) {
      shell(-4, s * 7.6, 0, [
        [-4.4, 3, 1],
        [-2.6, 4, 1.9],
        [2.6, 4, 1.9],
        [4.4, 3, 1],
      ]);
      for (const z of [-1.9, 1.9]) box(5, s * 8.4, z, 11, 0.5, 0.5, 2);
    }
    for (const s of [-1, 1]) {
      for (const x of [-15, -25]) {
        box(x, 7.8, s * 5, 8.4, 1.6, 2.7, 1);
        box(x + 4.6, 8, s * 5, 0.8, 1.1, 2.1, 2);
      }
      // The cheeks behind the bridge, each with an upper and a lower gun.
      shell(
        0,
        0,
        s * 8.4,
        [
          [16, 1.2, 1.4],
          [20, 3, 3],
          [28, 3, 3],
          [32, 1.4, 1.6],
        ],
        1,
      );
      for (const y of [-2.7, 1.9]) {
        box(28, y, s * 10.6, 7, 1, 1, 0);
        box(38, y, s * 10.6, 14, 0.46, 0.46, 2);
      }
      for (const u of [-1, 1]) {
        // A raked wing carries each of the four engines clear of the hull.
        const wing = [0, 0.34, 0.68, 1];
        for (let i = 1; i < wing.length; i++) {
          const rib = (t: number) => {
            const y = u * (3 + t * 4.4),
              z = s * (7.6 + t * 9.2);
            return [
              [-37 + t * 2, y - 0.8, z],
              [-37 + t * 2, y + 0.8, z],
              [-7 - t * 9, y + 0.6, z],
              [-7 - t * 9, y - 0.6, z],
            ] as Point[];
          };
          const [m, n] = [rib(wing[i - 1]), rib(wing[i])];
          for (let j = 0; j < 4; j++) {
            const k = (j + 1) % 4;
            out.push({ p: [m[j], m[k], n[k], n[j]], tone: 1 });
          }
        }
        const engine = (sections: number[][], tone = 0) =>
          shell(0, u * 8, s * 21, sections, tone);
        engine([
          [-9, 3.7, 3.4],
          [-4, 2.9, 2.6],
        ]);
        engine(
          [
            [-4, 2.3, 2.1],
            [-3, 2, 1.8],
          ],
          2,
        );
        for (const [i, l] of [
          [-20, 11],
          [-32, 11],
          [-41, 8],
        ])
          engine(
            [
              [i, 4.2, 3.9],
              [i + 0.9, 4.8, 4.5],
              [i + l - 0.9, 4.8, 4.5],
              [i + l, 4.2, 3.9],
            ],
            i === -32 ? 1 : 0,
          );
        engine([
          [-55, 2.6, 2.5],
          [-50, 3.9, 3.6],
          [-42, 4.2, 3.9],
        ]);
        engine(
          [
            [-57, 2.1, 2],
            [-55, 2.4, 2.3],
          ],
          3,
        );
        box(-27, u * 12.7, s * 21, 20, 0.5, 1.6, 2);
      }
    }
    // The snub fighter's place at the stern.
    shell(
      0,
      0.4,
      0,
      [
        [-62, 1.4, 1],
        [-57, 2.8, 1.9],
        [-49, 2.8, 2.1],
        [-44, 1.8, 1.5],
      ],
      1,
    );
    for (const s of [-1, 1]) box(-56, 0.4, s * 4, 8, 0.4, 1.8, 1);
  } else if (clip) {
    shell(0, 0, 0, [
      [-34, 12, 8],
      [-25, 15, 11],
      [-1, 15, 11],
      [14, 12, 9],
      [27, 10, 7, -2],
      [36, 5, 4, -3],
    ]);
    for (let i = -24; i < 7; i += 6) box(i, 1, 0, 4.8, 11, 15.2, 1);
    shell(
      0,
      0,
      0,
      [
        [9, 7, 1, 10],
        [16, 9, 3.5, 8],
        [25, 7, 3, 6],
        [32, 4, 1, 3],
      ],
      3,
    );
    box(-23, 13, 0, 16, 1.5, 5, 1);
    for (const s of [-1, 1]) {
      box(-6, 0, s * 16, 36, 3, 4);
      pod(-15, 2, s * 21, 1.15);
      pod(13, -4, s * 14, 0.73);
      box(23, -6, s * 8, 26, 0.9, 1, 2);
      box(-10, 12, s * 10, 29, 0.45, 0.78, 2);
    }
  } else {
    shell(0, 0, 0, [
      [-34, 6, 3],
      [-26, 12, 5],
      [-8, 10, 6],
      [8, 7, 4],
      [30, 4, 2],
      [43, 0.7, 0.6],
    ]);
    shell(
      0,
      0,
      0,
      [
        [2, 4, 1, 4],
        [11, 4, 3, 5],
        [18, 3, 2, 4],
        [26, 1, 1, 2],
      ],
      3,
    );
    for (const s of [-1, 1]) {
      shell(
        0,
        0,
        0,
        [
          [-34, 2, 0.4, 2, s * 37],
          [-26, 12, 0.8, 1, s * 27],
          [-10, 15, 1.3, 0, s * 16],
          [16, 2, 1, 0, s * 6],
        ],
        1,
      );
      pod(-16, 2, s * 11, 1);
      box(-12, 1, s * 30, 24, 0.6, 1, 2);
      shell(
        0,
        0,
        0,
        [
          [-31, 1, 7, 7, s * 13],
          [-24, 1, 4, 6, s * 12],
          [-15, 1, 1, 4, s * 12],
        ],
        1,
      );
    }
  }
  return out;
}
// Shades a drawing made of plain pieces and lines, with a depth for each dot,
// so that parts which pass through each other come out right. It draws larger
// than the screen needs and scales down, which smooths the edges.
function solid(
  canvas: HTMLCanvasElement,
  mesh: Face[],
  angle: number,
  pitch: number,
  w: number,
  h: number,
) {
  const ratio = Math.min(devicePixelRatio, 2),
    fine = Math.max(1, Math.min(2 * ratio, 2000 / w)),
    W = Math.round(w * fine),
    H = Math.round(h * fine);
  const c = Math.cos(angle),
    s = Math.sin(angle),
    cp = Math.cos(pitch),
    sp = Math.sin(pitch);
  const box = [Infinity, -Infinity, Infinity, -Infinity];
  const turned = mesh.map((f) =>
    f.p.map(([x, y, d]) => {
      const v = d * c + x * s,
        at = [c * x - s * d, -y * cp + v * sp, v * cp + y * sp];
      box[0] = Math.min(box[0], at[0]);
      box[1] = Math.max(box[1], at[0]);
      box[2] = Math.min(box[2], at[1]);
      box[3] = Math.max(box[3], at[1]);
      return at;
    }),
  );
  const k = Math.min(
    (0.83 * W) / Math.max(0.01, box[1] - box[0]),
    (0.86 * H) / Math.max(0.01, box[3] - box[2]),
  );
  const place = ([x, y, z]: number[]) => [
    W * 0.5 + (x - (box[0] + box[1]) / 2) * k,
    H * 0.49 + (y - (box[2] + box[3]) / 2) * k,
    z,
  ];
  const picture = new ImageData(W, H),
    dots = new Uint32Array(picture.data.buffer),
    depth = new Float32Array(W * H).fill(-Infinity);
  // The bytes of a dot lie as alpha, blue, green, red from the top.
  const ink = (r: number, g: number, b: number) =>
    ((255 << 24) | (b << 16) | (g << 8) | r) >>> 0;
  const shade = (tone: number) => {
    if (tone === 3) return ink(139, 249, 255);
    if (tone === 4) return ink(76, 200, 222);
    // Hue 192, more light the higher the tone.
    const light = Math.max(0.08, Math.min(0.56, 0.235 + tone * 0.085)),
      strong = 0.69 * light;
    return ink(
      255 * (light - strong),
      255 * (light + strong * 0.6),
      255 * (light + strong),
    );
  };
  mesh.forEach((f, n) => {
    if (f.p.length < 3) return;
    const p = turned[n].map(place),
      color = shade(f.tone);
    for (let i = 2; i < p.length; i++) {
      const [a, b, d] = [p[0], p[i - 1], p[i]];
      const area =
        (b[0] - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (b[1] - a[1]);
      if (Math.abs(area) < 0.01) continue;
      const top = Math.max(0, Math.ceil(Math.min(a[1], b[1], d[1]))),
        end = Math.min(H - 1, Math.floor(Math.max(a[1], b[1], d[1])));
      for (let y = top; y <= end; y++) {
        let [from, to] = [Infinity, -Infinity];
        for (const [q, r] of [
          [a, b],
          [b, d],
          [d, a],
        ])
          if (
            q[1] !== r[1] &&
            y >= Math.min(q[1], r[1]) &&
            y <= Math.max(q[1], r[1])
          ) {
            const x = q[0] + ((y - q[1]) / (r[1] - q[1])) * (r[0] - q[0]);
            from = Math.min(from, x);
            to = Math.max(to, x);
          }
        for (
          let x = Math.max(0, Math.ceil(from)), last = Math.min(W - 1, to);
          x <= last;
          x++
        ) {
          const u =
              ((x - a[0]) * (d[1] - a[1]) - (d[0] - a[0]) * (y - a[1])) / area,
            v =
              ((b[0] - a[0]) * (y - a[1]) - (x - a[0]) * (b[1] - a[1])) / area,
            z = a[2] + u * (b[2] - a[2]) + v * (d[2] - a[2]),
            at = y * W + x;
          if (z > depth[at]) {
            depth[at] = z;
            dots[at] = color;
          }
        }
      }
    }
  });
  // Lines lie on the pieces they border, so they win when nearly level.
  const edge = ink(126, 232, 250),
    wide = Math.max(1, Math.round(0.8 * fine));
  mesh.forEach((f, n) => {
    if (f.p.length !== 2) return;
    const [a, b] = turned[n].map(place),
      steps = Math.ceil(Math.max(Math.abs(b[0] - a[0]), Math.abs(b[1] - a[1])));
    for (let i = 0; i <= steps; i++) {
      const t = i / (steps || 1),
        x = Math.round(a[0] + (b[0] - a[0]) * t - wide / 2),
        y = Math.round(a[1] + (b[1] - a[1]) * t - wide / 2),
        z = a[2] + (b[2] - a[2]) * t + 0.35;
      for (let j = 0; j < wide * wide; j++) {
        const [u, v] = [x + (j % wide), y + Math.floor(j / wide)],
          at = v * W + u;
        if (u >= 0 && v >= 0 && u < W && v < H && z > depth[at])
          dots[at] = edge;
      }
    }
  });
  const large = document.createElement("canvas");
  large.width = W;
  large.height = H;
  large.getContext("2d")!.putImageData(picture, 0, 0);
  canvas.width = Math.round(w * ratio);
  canvas.height = Math.round(h * ratio);
  const ctx = canvas.getContext("2d")!;
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(large, 0, 0, canvas.width, canvas.height);
}
// Project only on view changes. Fixed camera when idle to save GPU time during play.
export function draw(
  canvas: HTMLCanvasElement,
  mesh: Face[],
  angle: number,
  pitch: number,
) {
  const rect = canvas.getBoundingClientRect(),
    w = rect.width,
    h = rect.height;
  if (!w || !h || !mesh.length) return;
  if (mesh[0].plain) return solid(canvas, mesh, angle, pitch, w, h);
  const ratio = Math.min(devicePixelRatio, 2);
  canvas.width = Math.round(w * ratio);
  canvas.height = Math.round(h * ratio);
  const ctx = canvas.getContext("2d")!;
  const c = Math.cos(angle),
    s = Math.sin(angle),
    cp = Math.cos(pitch),
    sp = Math.sin(pitch);
  let l = Infinity,
    r = -Infinity,
    t = Infinity,
    b = -Infinity;
  const projected = mesh
    .map((f) => {
      let z = 0;
      const p = f.p.map(([x, y, d]) => {
        const u = c * x - s * d,
          v = d * c + x * s,
          q = -y * cp + v * sp;
        z += v * cp + y * sp;
        l = Math.min(l, u);
        r = Math.max(r, u);
        t = Math.min(t, q);
        b = Math.max(b, q);
        return [u, q];
      });
      return { p, z: z / p.length, tone: f.tone };
    })
    .sort((a, b) => a.z - b.z);
  const k = Math.min(
    (0.83 * w) / Math.max(0.01, r - l),
    (0.86 * h) / Math.max(0.01, b - t),
  );
  ctx.scale(ratio, ratio);
  ctx.translate(w * 0.5, h * 0.49);
  ctx.scale(k, k);
  ctx.translate(-(r + l) / 2, -(b + t) / 2);
  ctx.lineJoin = "round";
  ctx.lineWidth = (mesh.length > 4000 ? 0.28 : 0.72) / k;
  for (const { p, tone, z } of projected) {
    ctx.beginPath();
    p.forEach(([x, y]) => ctx.lineTo(x, y));
    ctx.closePath();
    const a = p[0],
      d = p[1],
      e = p[2],
      f = (d[0] - a[0]) * (e[1] - a[1]) - (d[1] - a[1]) * (e[0] - a[0]);
    const lum =
      20 + tone * 7 + (f > 0 ? 8 : 0) + Math.min(8, Math.max(-8, z * 0.3));
    ctx.fillStyle =
      tone === 3 ? "#8bf9ff" : "hsl(" + (191 + tone * 2) + " 69% " + lum + "%)";
    ctx.fill();
    ctx.strokeStyle =
      tone === 3 ? "#e3ffff" : mesh.length > 4000 ? "#88f5ff85" : "#86efffdb";
    ctx.stroke();
  }
}
