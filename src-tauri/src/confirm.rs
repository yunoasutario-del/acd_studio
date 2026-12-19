// 確認のダイアログのボタン（小さな作業 2 の件 1・2。F28）。
// tauri-plugin-dialog 2.8.3 は既定のボタンを選べず、いつも 1 つ目が既定（Enter）になる。ダイアログを Cancel で閉じた
// （Windows では Esc・×）ときは、最後のボタン（キャンセルの位置）を押したことにして返す（小さな作業 1 の件 1 で調べた）。
// そのため、元に戻せないことをする確認は 3 つのボタンにし、1 つ目（既定）を「しない」側、2 つ目を「する」側、
// 3 つ目を「キャンセル」（Esc・×）にする。進むのは「する」側の文字とぴったり同じときだけ
use serde::Serialize;
use tauri_plugin_dialog::{MessageDialogButtons, MessageDialogResult};

pub const CANCEL: &str = "キャンセル";

// 「しない」側（keep）と「する」側（act）の文字
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confirm {
    pub keep: &'static str,
    pub act: &'static str,
}

impl Confirm {
    // 1 つ目（既定。Enter）が「しない」側、2 つ目が「する」側、3 つ目が「キャンセル」（Esc・×）
    pub fn buttons(&self) -> MessageDialogButtons {
        MessageDialogButtons::YesNoCancelCustom(
            self.keep.to_string(),
            self.act.to_string(),
            CANCEL.to_string(),
        )
    }

    // 結果が「する」側の文字とぴったり同じときだけ true。「しない」「キャンセル」・文字のない結果・閉じたときは false
    pub fn accepted(&self, result: &MessageDialogResult) -> bool {
        matches!(result, MessageDialogResult::Custom(label) if label == self.act)
    }
}

// 提出の確認（submit.rs「AtCoder に提出しますか」。件 1）
pub const SUBMIT: Confirm = Confirm {
    keep: "提出しない",
    act: "提出する",
};

// 件 2 の 5 つ
pub const TRUST: Confirm = Confirm {
    keep: "信頼しない",
    act: "信頼する",
};
pub const DISCARD: Confirm = Confirm {
    keep: "変更を捨てない",
    act: "変更を捨てる",
};
pub const OVERWRITE_EXPECTED: Confirm = Confirm {
    keep: "上書きしない",
    act: "上書きする",
};
pub const DELETE_LINK: Confirm = Confirm {
    keep: "削除しない",
    act: "削除する",
};
pub const TRASH: Confirm = Confirm {
    keep: "ゴミ箱に移さない",
    act: "ゴミ箱に移す",
};
pub const CLEAR_HISTORY: Confirm = Confirm {
    keep: "消去しない",
    act: "消去する",
};

// 外部での変更（D-038）。行うことが 2 つあるので、既定は「再読み込み」のまま。Esc・× は「キャンセル」（何もしない）
pub const RELOAD: &str = "再読み込み";
pub const OVERWRITE: &str = "上書き";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ExternalChoice {
    Reload,
    Overwrite,
    Cancel,
}

// 1 つ目（既定。Enter）が「再読み込み」、2 つ目が「上書き」、3 つ目が「キャンセル」（Esc・×）
pub fn external_change_buttons() -> MessageDialogButtons {
    MessageDialogButtons::YesNoCancelCustom(
        RELOAD.to_string(),
        OVERWRITE.to_string(),
        CANCEL.to_string(),
    )
}

// 「再読み込み」「上書き」の文字とぴったり同じときだけ、そのとおりにする。ほかは何もしない
pub fn external_change_choice(result: &MessageDialogResult) -> ExternalChoice {
    match result {
        MessageDialogResult::Custom(label) if label == RELOAD => ExternalChoice::Reload,
        MessageDialogResult::Custom(label) if label == OVERWRITE => ExternalChoice::Overwrite,
        _ => ExternalChoice::Cancel,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ボタンの文字（OS のダイアログでの並びの順）
    fn labels(buttons: &MessageDialogButtons) -> Vec<String> {
        match buttons {
            MessageDialogButtons::OkCustom(ok) => vec![ok.clone()],
            MessageDialogButtons::OkCancelCustom(ok, cancel) => vec![ok.clone(), cancel.clone()],
            MessageDialogButtons::YesNoCancelCustom(yes, no, cancel) => {
                vec![yes.clone(), no.clone(), cancel.clone()]
            }
            other => panic!("文字を決めていないボタン：{other:?}"),
        }
    }

    // ダイアログを Cancel で閉じた（Windows では Esc・×）ときに、tauri-plugin-dialog 2.8.3 が返す結果。
    // プラグインは、最後のボタン（キャンセルの位置）を押したことにして返す（desktop.rs の show_message_dialog）
    fn closed_result(buttons: &MessageDialogButtons) -> MessageDialogResult {
        match buttons {
            MessageDialogButtons::OkCancelCustom(_, cancel)
            | MessageDialogButtons::YesNoCancelCustom(_, _, cancel) => {
                MessageDialogResult::Custom(cancel.clone())
            }
            _ => MessageDialogResult::Cancel,
        }
    }

    fn pressed(label: &str) -> MessageDialogResult {
        MessageDialogResult::Custom(label.to_string())
    }

    const ALL: [Confirm; 7] = [
        SUBMIT,
        TRUST,
        DISCARD,
        OVERWRITE_EXPECTED,
        DELETE_LINK,
        TRASH,
        CLEAR_HISTORY,
    ];

    // S2-01・S2-02：既定（1 つ目。Enter）は「しない」側、2 つ目が「する」側、Esc・× は 3 つ目の「キャンセル」
    #[test]
    fn puts_the_safe_button_first_and_cancel_last() {
        for confirm in ALL {
            assert_eq!(
                labels(&confirm.buttons()),
                [confirm.keep, confirm.act, CANCEL],
                "{confirm:?}"
            );
        }
        assert_eq!(
            labels(&SUBMIT.buttons()),
            ["提出しない", "提出する", "キャンセル"]
        );
    }

    // S2-01・S2-02：Enter（既定の 1 つ目）・Esc・×・「しない」・「キャンセル」では進まない。「する」側の文字とぴったり同じときだけ進む
    #[test]
    fn goes_on_only_with_the_act_button() {
        for confirm in ALL {
            let buttons = confirm.buttons();
            let enter = pressed(&labels(&buttons)[0]);
            assert!(!confirm.accepted(&enter), "Enter：{confirm:?}");
            assert!(
                !confirm.accepted(&closed_result(&buttons)),
                "Esc：{confirm:?}"
            );
            assert!(!confirm.accepted(&pressed(confirm.keep)), "{confirm:?}");
            assert!(!confirm.accepted(&pressed(CANCEL)), "{confirm:?}");
            assert!(confirm.accepted(&pressed(confirm.act)), "{confirm:?}");
            // 文字のない結果・違う文字では進まない
            for other in [
                MessageDialogResult::Ok,
                MessageDialogResult::Yes,
                MessageDialogResult::No,
                MessageDialogResult::Cancel,
                pressed(&format!("{} ", confirm.act)),
                pressed(""),
            ] {
                assert!(!confirm.accepted(&other), "{other:?}：{confirm:?}");
            }
        }
    }

    // 件 2 の外部での変更（足す条件 b）：Esc・× で閉じると、何もしない（今までは「上書き」になっていた）
    #[test]
    fn does_nothing_when_the_external_change_dialog_is_closed() {
        let buttons = external_change_buttons();
        assert_eq!(
            external_change_choice(&closed_result(&buttons)),
            ExternalChoice::Cancel
        );
        assert_eq!(labels(&buttons), ["再読み込み", "上書き", "キャンセル"]);
        assert_eq!(
            external_change_choice(&pressed(CANCEL)),
            ExternalChoice::Cancel
        );
        // 既定（Enter）は今までどおり「再読み込み」。「上書き」は押したときだけ
        assert_eq!(
            external_change_choice(&pressed(&labels(&buttons)[0])),
            ExternalChoice::Reload
        );
        assert_eq!(
            external_change_choice(&pressed(OVERWRITE)),
            ExternalChoice::Overwrite
        );
        // 文字のない結果・違う文字では何もしない
        for other in [
            MessageDialogResult::Ok,
            MessageDialogResult::Yes,
            MessageDialogResult::No,
            MessageDialogResult::Cancel,
            pressed("上書き "),
        ] {
            assert_eq!(
                external_change_choice(&other),
                ExternalChoice::Cancel,
                "{other:?}"
            );
        }
    }
}
