import type { WheelEvent } from "react";
import FileIcon from "../sidebar/FileIcon";
import { tabLabel } from "./tabLabel";
import type { Tab } from "./useTabs";

type Props = {
  tabs: Tab[];
  activePath: string | null;
  onSelect: (path: string) => void;
  onClose: (path: string) => void;
  // 中央のファイルでないタブ（「過去問」Phase 24・「設定」Phase 26。元の版の D-236・D-246）。ファイルのタブの左に、渡した順に出す
  specials?: SpecialTab[];
};

export type SpecialTab = {
  id: string;
  label: string;
  title: string;
  active: boolean;
  onSelect: () => void;
  onClose: () => void;
};

// タブの列の上でホイールを縦に回すと、横に送る（横の動きがあるときはそのまま。D-191）
function scrollSideways(event: WheelEvent<HTMLDivElement>) {
  if (Math.abs(event.deltaY) > Math.abs(event.deltaX)) {
    event.currentTarget.scrollLeft += event.deltaY;
  }
}

// エディタのタブの列（作業 4b、原典 §4.5「複数ファイルのタブ」）
function TabBar({ tabs, activePath, onSelect, onClose, specials = [] }: Props) {
  if (tabs.length === 0 && specials.length === 0) {
    return null;
  }
  return (
    <div className="tab-bar" role="tablist" onWheel={scrollSideways}>
      {specials.map((special) => (
        <div
          key={special.id}
          className={`tab tab-special tab-${special.id} ${special.active ? "active" : ""}`}
          role="tab"
          aria-selected={special.active}
          title={special.title}
          onClick={special.onSelect}
        >
          <span className="tab-name">{special.label}</span>
          <button
            type="button"
            className="tab-close"
            aria-label={`${special.label} を閉じる`}
            onClick={(event) => {
              event.stopPropagation();
              special.onClose();
            }}
          >
            ×
          </button>
        </div>
      ))}
      {tabs.map((tab) => {
        const { name, folder } = tabLabel(tab, tabs);
        const active = tab.path === activePath;
        return (
          <div
            key={tab.path}
            className={`tab ${active ? "active" : ""}`}
            role="tab"
            aria-selected={active}
            title={tab.readOnly ? tab.readOnly.location : tab.path}
            onClick={() => onSelect(tab.path)}
          >
            <FileIcon name={name} isDir={false} open={false} />
            <span className="tab-name">{name}</span>
            {folder && <span className="tab-folder">{folder}</span>}
            {tab.readOnly && <span className="tab-readonly">読み取り専用</span>}
            {tab.dirty && (
              <span className="tab-dirty" aria-label="未保存">
                ●
              </span>
            )}
            <button
              type="button"
              className="tab-close"
              aria-label={`${name} を閉じる`}
              onClick={(event) => {
                event.stopPropagation();
                onClose(tab.path);
              }}
            >
              ×
            </button>
          </div>
        );
      })}
    </div>
  );
}

export default TabBar;
