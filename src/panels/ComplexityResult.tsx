import { useState } from "react";
import type { ComplexityStep, ComplexitySummary } from "../ipc/run";
import {
  CHART,
  COMPLEXITY_NOTES,
  chartOf,
  formatMs,
  fullLine,
  growthLine,
  memoryLine,
  progressText,
  ratioText,
  rowsOf,
  type ComplexityState,
  type LimitLine,
} from "./complexityView";

// 「テスト結果」のタブの、計算量の結果（Phase 43。F33）：まとめ・グラフ・段ごとの表

function Limit({ line }: { line: LimitLine }) {
  return (
    <div>
      {line.text}
      {line.over && <span className="complexity-over">（{line.over}）</span>}
    </div>
  );
}

// 両対数のグラフ（手書きの SVG）。値は下の表にもあるので、マウスを乗せたときの表示は補い
function ComplexityChart({ steps, summary }: { steps: ComplexityStep[]; summary: ComplexitySummary }) {
  const [hovered, setHovered] = useState<number | null>(null);
  const chart = chartOf(steps, summary);
  if (!chart) {
    return null;
  }
  const { width, height, left, right, top, bottom } = CHART;
  const marks = [
    ...chart.points.map((point) => ({ ...point, estimated: false })),
    ...(chart.estimate
      ? [{ x: chart.estimate.x, y: chart.estimate.y, ms: chart.estimate.ms, denominator: 1, used: false, estimated: true }]
      : []),
  ];
  const active = hovered === null ? null : (marks[hovered] ?? null);
  // いちばん近い点を選ぶ（点の上にぴったり乗せなくてもよいように）
  const pick = (clientX: number, box: DOMRect) => {
    const x = ((clientX - box.left) / box.width) * width;
    const near = marks.reduce((best, mark, index) => (Math.abs(mark.x - x) < Math.abs(marks[best].x - x) ? index : best), 0);
    setHovered(near);
  };
  const label = active
    ? `割合 ${ratioText(active.denominator)}：${active.estimated ? `約 ${formatMs(active.ms)}（見積もり）` : formatMs(active.ms)}`
    : "";
  return (
    <figure className="complexity-chart">
      <svg
        viewBox={`0 0 ${width} ${height}`}
        role="img"
        aria-label="大きさの割合と時間のグラフ（両対数）。値は下の表にあります"
        onPointerMove={(event) => pick(event.clientX, event.currentTarget.getBoundingClientRect())}
        onPointerLeave={() => setHovered(null)}
      >
        {chart.yTicks.map((tick) => (
          <g key={tick.label}>
            <line className="complexity-grid" x1={left} x2={width - right} y1={tick.y} y2={tick.y} />
            <text className="complexity-tick" x={left - 8} y={tick.y + 4} textAnchor="end">
              {tick.label}
            </text>
          </g>
        ))}
        {chart.xTicks.map((tick) => (
          <text key={tick.label} className="complexity-tick" x={tick.x} y={height - bottom + 16} textAnchor="middle">
            {tick.label}
          </text>
        ))}
        <text className="complexity-tick" x={(left + width - right) / 2} y={height - 6} textAnchor="middle">
          大きさの割合
        </text>
        <line className="complexity-limit" x1={left} x2={width - right} y1={chart.limitY} y2={chart.limitY} />
        <text
          className="complexity-tick"
          x={left + 4}
          y={chart.limitY < top + 14 ? chart.limitY + 14 : chart.limitY - 5}
        >
          時間の制限 {summary.limits.timeMs} ms
        </text>
        {active && <line className="complexity-crosshair" x1={active.x} x2={active.x} y1={top} y2={height - bottom} />}
        {chart.line && <path className="complexity-line" d={chart.line} />}
        {chart.estimate && <path className="complexity-line complexity-estimate" d={chart.estimate.line} />}
        {marks.map((mark, index) => (
          <circle
            key={index}
            className={mark.used ? "complexity-dot used" : "complexity-dot"}
            cx={mark.x}
            cy={mark.y}
            r={index === hovered ? 5.5 : 4}
          />
        ))}
        {active && (
          <text
            className="complexity-readout"
            x={active.x > width / 2 ? active.x - 8 : active.x + 8}
            y={Math.max(active.y - 12, top + 10)}
            textAnchor={active.x > width / 2 ? "end" : "start"}
          >
            {label}
          </text>
        )}
      </svg>
      <figcaption className="test-note">
        両対数。塗った点は伸び方に使った段、中抜きの点は使わない段{chart.estimate ? "と見積もり、点線は見積もり" : ""}
      </figcaption>
    </figure>
  );
}

function ComplexityResult({ state }: { state: ComplexityState }) {
  const { steps, progress, summary } = state;
  const growth = summary && growthLine(summary);
  return (
    <div className="complexity">
      {COMPLEXITY_NOTES.map((note) => (
        <div key={note} className="test-note">
          {note}
        </div>
      ))}
      {progress && <div className="test-summary">{progressText(progress)}</div>}
      {summary && (
        <div className="complexity-summary">
          {growth && <div className="complexity-growth">{growth}</div>}
          {summary.note && <div>{summary.note}。</div>}
          {!summary.interrupted && <Limit line={fullLine(summary)} />}
          <Limit line={memoryLine(summary)} />
        </div>
      )}
      {summary && <ComplexityChart steps={steps} summary={summary} />}
      {steps.length > 0 && (
        <table className="history-table complexity-table">
          <thead>
            <tr>
              <th>割合</th>
              <th>入力の大きさ</th>
              <th>時間（最小）</th>
              <th>時間（最大）</th>
              <th>メモリ</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {rowsOf(steps, summary).map((row) => (
              <tr key={row.ratio}>
                <td>{row.ratio}</td>
                <td>{row.bytes}</td>
                <td>{row.min}</td>
                <td>{row.max}</td>
                <td>{row.memory}</td>
                <td>{row.note}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
    </div>
  );
}

export default ComplexityResult;
