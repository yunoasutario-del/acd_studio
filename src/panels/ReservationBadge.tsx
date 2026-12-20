// ツールバーの予約（Windows 版の Phase 41。docs/windows-features-plan.md 25 章の決めたこと 7）。残り時間のすぐ左に出す。
// 待っている間・読み直しの間は「取り消す」、作り始めたあとは「止める」。数えるのはこの部品の中で 1 秒ごと（PC の時計）
import { useEffect, useState } from "react";
import { badgeView, type ActiveReservation } from "../sidebar/reserveView.ts";

const nowSeconds = () => Math.floor(Date.now() / 1000);

type Props = {
  reservation: ActiveReservation | null;
  onCancel: () => void;
  onStop: () => void;
};

function ReservationBadge({ reservation, onCancel, onStop }: Props) {
  const [now, setNow] = useState(nowSeconds);
  const shown = reservation !== null;

  useEffect(() => {
    if (!shown) {
      return;
    }
    setNow(nowSeconds());
    const timer = window.setInterval(() => setNow(nowSeconds()), 1000);
    return () => window.clearInterval(timer);
  }, [shown]);

  if (reservation === null) {
    return null;
  }
  const view = badgeView(reservation, now);
  return (
    <span className="reservation-badge" role="status">
      <span className="reservation-badge-text">{view.text}</span>
      {view.button === "cancel" ? (
        <button type="button" className="settings-button reservation-badge-button" onClick={onCancel}>
          取り消す
        </button>
      ) : (
        <button type="button" className="settings-button reservation-badge-button" onClick={onStop}>
          止める
        </button>
      )}
    </span>
  );
}

export default ReservationBadge;
