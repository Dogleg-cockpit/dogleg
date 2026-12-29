import type { Face, Point } from "./airframe";
// RSI Aurora Mk II with its wings folded back, drawn by hand from a written
// description of the ship. Nothing here comes from the game's files.
//
// Places are in percent of the length: `x` from the nose (0) to the wing tips
// (100), `out` from the center line and `up` from the middle of the hull.
type Spot = [out: number, up: number];
type Ring = [x: number, ...Spot[]];
const GLASS = 3,
  SIDE_GLASS = 4;
export function aurora(): Face[] {
  const out: Face[] = [];
  const at = (x: number, z: number, up: number): Point => [
    60 - x * 1.2,
    up * 1.2,
    z * 1.2,
  ];
  const mix = (a: Point, b: Point, t: number) =>
    a.map((v, i) => v + (b[i] - v) * t) as Point;
  const line = (a: Point, b: Point) => {
    out.push({ p: [a, b], tone: 0 });
  };
  // One flat piece with lines around it. `core` is a spot inside the part,
  // which tells its outside.
  function pane(p: Point[], tone: number, core: Point) {
    const [a, b, c, d = p[2]] = p;
    const u = b.map((v, i) => v - a[i] + c[i] - d[i]),
      w = d.map((v, i) => v - a[i] + c[i] - b[i]);
    let n = [
      u[1] * w[2] - u[2] * w[1],
      u[2] * w[0] - u[0] * w[2],
      u[0] * w[1] - u[1] * w[0],
    ];
    const size = Math.hypot(...n);
    if (size < 0.01) return;
    const mid = mix(mix(a, b, 0.5), mix(d, c, 0.5), 0.5);
    const away = n.reduce((sum, v, i) => sum + v * (mid[i] - core[i]), 0);
    n = n.map((v) => v / (away < 0 ? -size : size));
    // Light from above, a little from ahead and from the right.
    const light =
      tone >= GLASS ? tone : tone + 1.5 * n[1] + 0.7 * n[0] + 0.5 * n[2];
    out.push({ p, tone: light, plain: true });
    p.forEach((v, i) => line(v, p[(i + 1) % p.length]));
  }
  // A part that runs along the ship, from rings of the same number of spots.
  function loft(side: number, rings: Ring[], tone = 0, ends = tone) {
    const all = rings.map(([x, ...spots]) =>
      (spots as Spot[]).map(([z, up]) => at(x, side * z, up)),
    );
    const middle = (ring: Point[]) =>
      ring[0].map(
        (_, i) => ring.reduce((sum, v) => sum + v[i], 0) / ring.length,
      ) as Point;
    for (let i = 1; i < all.length; i++) {
      const [a, b] = [all[i - 1], all[i]],
        core = mix(middle(a), middle(b), 0.5);
      a.forEach((_, j) => {
        const k = (j + 1) % a.length;
        pane([a[j], b[j], b[k], a[k]], tone, core);
      });
    }
    const core = middle(all[Math.floor(all.length / 2)]);
    for (const ring of [all[0], all[all.length - 1]])
      if (ring.length === 4) pane(ring, ends, core);
      else
        ring.forEach((v, j) =>
          pane([v, ring[(j + 1) % ring.length], middle(ring)], ends, core),
        );
  }
  const bar = (
    side: number,
    [x0, x1]: Spot,
    [z0, z1]: Spot,
    [low, high]: Spot,
    tone = 0,
    ends = tone,
  ) => {
    const ring = (x: number): Ring => [
      x,
      [z0, high],
      [z1, high],
      [z1, low],
      [z0, low],
    ];
    loft(side, [ring(x0), ring(x1)], tone, ends);
  };
  // A thin wing from its stations: x, inner and outer edge, and their heights.
  const wing = (side: number, stations: number[][], tone: number) =>
    loft(
      side,
      stations.map(([x, inner, outer, a, b]): Ring => {
        const edge = Math.min(0.7, (outer - inner) / 3);
        return [
          x,
          [inner + edge, a + 0.7],
          [outer - edge, b + 0.7],
          [outer, b],
          [outer - edge, b - 0.7],
          [inner + edge, a - 0.7],
          [inner, a],
        ];
      }),
      tone,
    );

  // The hull: half of it at each station, as the upper edge, the widest spot
  // and the lower edge.
  const hull: [number, Spot, Spot, Spot][] = [
    [0, [2.7, -0.4], [3.1, -1], [2.4, -1.6]],
    [2, [2.9, 0.4], [4, -1.1], [2.8, -2.3]],
    [10, [3.6, 3.3], [6.2, -1.2], [3.6, -4.6]],
    [15, [4.1, 5], [7.4, -1.2], [4, -5.6]],
    [22, [4.4, 6.4], [8.8, -1], [4.3, -6.6]],
    [30, [4.5, 7.4], [9.4, -0.8], [4.6, -7]],
    [40, [4.5, 7.4], [9.2, -0.6], [4.8, -7.1]],
    [50, [4.8, 6.6], [9.6, -0.4], [5, -7.4]],
    [60, [4.8, 5.6], [9.6, 0], [5, -5.6]],
    [71, [4.2, 4.8], [8.4, 1], [5, -2.4]],
  ];
  for (let i = 1; i < hull.length; i++) {
    const [[x0, top0, wide0, low0], [x1, top1, wide1, low1]] = [
      hull[i - 1],
      hull[i],
    ];
    const core = at((x0 + x1) / 2, 0, 0),
      glass = x1 <= 15;
    const deck = (s: number, [z, up]: Spot, x: number) => at(x, s * z, up);
    pane(
      [
        deck(-1, top0, x0),
        deck(-1, top1, x1),
        deck(1, top1, x1),
        deck(1, top0, x0),
      ],
      glass ? GLASS : 0.4,
      core,
    );
    pane(
      [
        deck(-1, low0, x0),
        deck(-1, low1, x1),
        deck(1, low1, x1),
        deck(1, low0, x0),
      ],
      x1 <= 10 ? SIDE_GLASS : 0,
      core,
    );
    for (const s of [-1, 1]) {
      const [a, b, c, d] = [
        deck(s, top0, x0),
        deck(s, top1, x1),
        deck(s, wide1, x1),
        deck(s, wide0, x0),
      ];
      // The side glass ends in a frame that leans forward.
      if (x1 === 15) {
        pane([a, b, d], SIDE_GLASS, core);
        pane([b, c, d], 0, core);
      } else pane([a, b, c, d], glass ? SIDE_GLASS : 0, core);
      pane([d, c, deck(s, low1, x1), deck(s, low0, x0)], 0, core);
    }
  }
  const nose = hull[0],
    stern = hull[hull.length - 1];
  for (const [ring, tone] of [
    [nose, 1],
    [stern, -0.8],
  ] as [typeof nose, number][]) {
    const [x, top, wide, low] = ring,
      core = at(35, 0, 0);
    pane(
      [
        at(x, -top[0], top[1]),
        at(x, top[0], top[1]),
        at(x, wide[0], wide[1]),
        at(x, -wide[0], wide[1]),
      ],
      tone,
      core,
    );
    pane(
      [
        at(x, -wide[0], wide[1]),
        at(x, wide[0], wide[1]),
        at(x, low[0], low[1]),
        at(x, -low[0], low[1]),
      ],
      tone,
      core,
    );
  }
  // Along the roof: the hatch behind the glass, the hood and its
  // vent, and the shield-shaped deck over the hold.
  loft(1, [
    [15.6, [-3, 5.4], [3, 5.4], [3.2, 5], [-3.2, 5]],
    [17, [-3, 7], [3, 7], [3.4, 5.4], [-3.4, 5.4]],
    [22.6, [-3, 8], [3, 8], [3.4, 6.4], [-3.4, 6.4]],
    [24.4, [-2.4, 7.4], [2.4, 7.4], [2.8, 6.6], [-2.8, 6.6]],
  ]);
  for (const x of [26, 30, 34]) bar(1, [x, x + 3.2], [-1.9, 1.9], [7, 8], 0.6);
  loft(1, [
    [37.6, [-2, 7.8], [2, 7.8], [2.6, 7.2], [-2.6, 7.2]],
    [39.4, [-2.2, 9], [2.2, 9], [2.9, 7.2], [-2.9, 7.2]],
    [44, [-2.2, 8.8], [2.2, 8.8], [2.9, 7], [-2.9, 7]],
  ]);
  loft(1, [
    [50, [-2.4, 6.9], [2.4, 6.9], [2.6, 6.2], [-2.6, 6.2]],
    [53, [-3.8, 7], [3.8, 7], [4, 6], [-4, 6]],
    [63, [-3.4, 6.2], [3.4, 6.2], [3.6, 5.2], [-3.6, 5.2]],
    [71.5, [-1, 5.5], [1, 5.5], [1.1, 4.6], [-1.1, 4.6]],
  ]);
  // The bar that joins the two booms over open space.
  bar(1, [76.4, 80.6], [-5.4, 5.4], [4.5, 5.5], 0.8);

  for (const s of [-1, 1]) {
    // A sharp blade along the flank, ending in a scoop.
    loft(
      s,
      [
        [3, [3.9, -0.9], [4.4, -1.2], [3.9, -1.5]],
        [16, [7, -0.6], [9, -1.2], [7, -1.8]],
        [28, [8.6, 0], [10.9, -1], [8.6, -2]],
        [34, [9, 0.2], [10.6, -0.8], [9, -1.8]],
      ],
      0.7,
    );
    // A pointed plate on the flank, and the long one beside the spine.
    loft(
      s,
      [
        [14, [5.7, 2.6], [6.3, 1.4], [6, 1.2]],
        [21, [5.7, 4.9], [8.5, 0.4], [7.6, 0.4]],
        [30, [5.8, 5.8], [9.2, 0.6], [8, 0.6]],
      ],
      0.5,
    );
    loft(
      s,
      [
        [26, [4.1, 8.2], [7, 5.6], [6.6, 4.6], [4.1, 7]],
        [28, [4.1, 9], [8.4, 6.6], [8, 5], [4.1, 7]],
        [50, [4.1, 8.4], [8.6, 6.8], [8.2, 5], [4.1, 6.4]],
        [60, [4.6, 6.6], [7.4, 5.6], [7.2, 4.4], [4.6, 5.2]],
      ],
      0.5,
    );
    // The shoulder: a heavy wedge that is higher on its inner side.
    loft(s, [
      [23, [9.7, 4.4], [10.2, 4.1], [10.2, 3.7], [9.7, 3.4]],
      [30, [9, 7.2], [14.4, 4.4], [14, 2.2], [9.2, 0]],
      [37, [9, 8.2], [18.5, 3.7], [17.8, 1.4], [9.4, -1]],
      [49, [9, 8.2], [18.3, 3.7], [17.6, 1.6], [9.4, -1]],
      [57, [9, 7], [16.6, 5], [16.2, 3.2], [9.4, 1]],
    ]);
    loft(
      s,
      [
        [31, [9.8, 7.9], [13.6, 5.8], [13.6, 4.8], [9.8, 6.8]],
        [36.6, [9.8, 8.8], [16.4, 5.6], [16.4, 4.6], [9.8, 7.6]],
        [48.6, [9.8, 8.8], [16.4, 5.6], [16.4, 4.6], [9.8, 7.6]],
      ],
      1,
    );
    // The engine in its pod below, with the slot of the braking thruster.
    loft(s, [
      [31.6, [12, 1.6], [15.4, 1.6], [16, 0.4], [15.4, -0.6], [12, -0.6]],
      [35, [11.4, 2.4], [16.6, 2.4], [17.6, 0.8], [16.6, -1.4], [11.4, -1.4]],
      [49, [11.4, 2.4], [16.6, 2.4], [17.6, 0.8], [16.6, -1.4], [11.4, -1.4]],
      [52, [11.8, 1.8], [16.2, 1.8], [17, 0.7], [16.2, -0.9], [11.8, -0.9]],
    ]);
    bar(s, [31, 31.6], [12.4, 15], [-0.2, 1.2], 1.6);
    bar(s, [52, 53.2], [12, 16.2], [-0.5, 1.4], GLASS);
    // The folded wings: long narrow blades above, shorter wider ones below.
    wing(
      s,
      [
        [43, 13.4, 17.2, 5.6, 5.1],
        [51, 9.4, 16.7, 6.7, 5.3],
        [60, 9, 16, 6.6, 5.4],
        [71, 9, 15.2, 6.5, 5.4],
        [80, 9, 14.5, 6.4, 5.4],
        [90.4, 9.2, 13.2, 6.3, 5.5],
      ],
      0.4,
    );
    wing(
      s,
      [
        [91.2, 9.2, 13.1, 6.3, 5.5],
        [100, 9.4, 10.2, 6.1, 6],
      ],
      0.8,
    );
    for (const x of [58, 62, 66])
      line(at(x, s * 10.6, 7.2), at(x + 3, s * 13.8, 6.5));
    line(at(53, s * 10, 7.4), at(71, s * 10, 7.2));
    wing(
      s,
      [
        [48.4, 10, 17, -1, -2.8],
        [51, 10, 18, -1, -3],
        [59, 10, 17.2, -1, -2.8],
        [76, 10, 17.2, -1, -2.8],
        [77, 10, 18, -1, -3],
        [84, 10, 18, -1, -3],
        [89, 10, 11, -1, -1.2],
      ],
      0.2,
    );
    // The hollow fin between them.
    wing(
      s,
      [
        [49.4, 9, 10, 0, 0],
        [57, 9, 16.4, 0, 0],
        [60, 9, 16.4, 0.1, 0],
      ],
      0.2,
    );
    wing(
      s,
      [
        [60, 13, 16.4, 0.1, 0],
        [70, 10.6, 13.2, 0.8, 0.7],
        [79, 8, 10.4, 1.6, 1.4],
      ],
      0.2,
    );
    // Booms at the stern.
    loft(
      s,
      [
        [66, [5, 4.4], [7.4, 4], [7.4, 2.4], [5, 2.4]],
        [72, [5, 5.4], [8, 5], [8, 2.6], [5, 2.6]],
        [80, [5, 5.8], [8, 5.4], [8, 2.8], [5, 2.8]],
        [81.4, [5.4, 5.4], [7.6, 5], [7.6, 3.2], [5.4, 3.2]],
      ],
      0,
      1.4,
    );
    // Four slim guns, two at the shoulders and two below the lower wings.
    bar(s, [35.6, 42], [17.8, 19.4], [0.3, 2.3], 0.6);
    bar(s, [30.4, 35.6], [18.3, 18.9], [1, 1.6], 2);
    loft(s, [
      [61, [13.4, -3], [14.4, -3], [14.4, -4.4], [13.4, -4.4]],
      [65, [12.8, -2.6], [15, -2.8], [14.6, -5.6], [13.2, -5.6]],
      [73, [13.4, -2.6], [14.4, -2.8], [14.2, -3.6], [13.6, -3.6]],
    ]);
    bar(s, [59.6, 65], [13.1, 14.7], [-7, -5.2], 0.6);
    bar(s, [54.6, 59.6], [13.6, 14.2], [-6.4, -5.8], 2);
    // Two missiles at each wing tip.
    for (const z of [12.4, 13.8]) {
      bar(s, [92.8, 97.6], [z - 0.35, z + 0.35], [5.2, 5.9], 1.6);
      bar(s, [84.6, 88.6], [z, z + 0.7], [-3.1, -2.4], 1.6);
    }
  }
  return out;
}
