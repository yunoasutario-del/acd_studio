// 「自分で入力して実行」の入力欄（Phase 45。F36）。「実行ログ」の下に、プログラムが動いている間だけ出す。
// 打ったものはプログラムの標準入力に渡るだけで、シェルではない。中身は、ここ（打ちかけ）と実行ログにだけある
import { useEffect, useRef, useState } from "react";
import { endRunInput, sendRunInput } from "../ipc/run";
import { afterSent, FLUSH_HINT, NOT_WAITING, sendsInput, tooLarge, type TypedRun } from "./typedInput";

type Props = {
  run: TypedRun;
  // ほかのタブを見ている間は隠す（打ちかけが消えないように、外さない）
  hidden: boolean;
  // 送り始めた（待っている印を消す）
  onSend: () => void;
};

// 欄の高さの上限（行）。貼り付けた行が多いときは、欄の中で動かす
const MAX_ROWS = 5;

function ManualInputBar({ run, hidden, onSend }: Props) {
  const [draft, setDraft] = useState("");
  const [notice, setNotice] = useState<string | null>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const sending = useRef(false);

  // 始めたらすぐ打てる。終わって欄が消えても、キーの行き先はエディタやボタンに移さない
  // （余分に押した Enter で、コードに改行が入ったり、もう一度始まったりしないように）
  useEffect(() => {
    if (!hidden) {
      field.current?.focus();
    }
  }, [hidden]);
  // 入力の所に来たら、「まだ入力の所ではありません」を消す
  useEffect(() => {
    if (run.waiting) {
      setNotice(null);
    }
  }, [run.waiting]);

  async function send() {
    if (sending.current || run.ended) {
      return;
    }
    const large = tooLarge(draft);
    if (large !== null) {
      setNotice(large);
      return;
    }
    sending.current = true;
    onSend();
    try {
      if (await sendRunInput(run.id, draft)) {
        setDraft((current) => afterSent(current, draft));
        setNotice(null);
      } else {
        // 送らずに、欄に残す（F36 の 8）
        setNotice(NOT_WAITING);
      }
    } catch (e) {
      setNotice(String(e));
    } finally {
      sending.current = false;
    }
  }

  return (
    <div className="manual-input" hidden={hidden}>
      <div className="manual-input-row">
        <textarea
          ref={field}
          rows={Math.min(draft.split("\n").length, MAX_ROWS)}
          value={draft}
          disabled={run.ended}
          spellCheck={false}
          autoComplete="off"
          placeholder={run.ended ? "入力を終えました" : "プログラムに渡す入力を打って Enter"}
          aria-label="プログラムに渡す入力"
          onChange={(event) => {
            setDraft(event.target.value);
            setNotice(null);
          }}
          onKeyDown={(event) => {
            const { key, shiftKey, repeat, keyCode } = event;
            const isComposing = event.nativeEvent.isComposing;
            if (sendsInput({ key, shiftKey, repeat, isComposing, keyCode })) {
              event.preventDefault();
              void send();
            } else if (key === "Enter" && repeat && !isComposing) {
              event.preventDefault();
            }
          }}
        />
        <button
          type="button"
          className="panel-action"
          disabled={run.ended}
          title="入力がもうないことを知らせます（EOF）。while (cin >> x) のように、終わりまで読むプログラムで使います。ふつうは押さなくてかまいません"
          onClick={() => void endRunInput(run.id).catch((e) => setNotice(String(e)))}
        >
          入力を終える
        </button>
      </div>
      <div className="manual-input-note" role="status">
        {notice !== null ? (
          <span className="manual-input-notice">{notice}</span>
        ) : run.waiting ? (
          "入力を待っています。"
        ) : (
          ""
        )}{" "}
        {FLUSH_HINT}
      </div>
    </div>
  );
}

export default ManualInputBar;
