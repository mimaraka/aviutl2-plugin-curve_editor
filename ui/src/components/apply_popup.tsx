import React from 'react';
import { FontAwesomeIcon } from '@fortawesome/react-fontawesome';
import { faCheck, faLock, faMagnifyingGlass } from '@fortawesome/free-solid-svg-icons';
import '../style/apply_popup.scss';


interface ApplyPopupItem {
    label: string;
    // Curve Editorのカーブを適用済みか
    applied: boolean;
    enabled: boolean;
    // 選ばれたときに、そのままホストに返す値
    target: unknown;
}

interface ApplyPopupEffect {
    label: string;
    locked: boolean;
    items: ApplyPopupItem[];
}

export interface ApplyPopupData {
    // 適用するプリセットのIDと名前。編集中のカーブを適用する場合はnull
    curveId: number | null;
    name: string | null;
    hasSelection: boolean;
    effects: ApplyPopupEffect[];
}

// ポップアップを開くきっかけになった場所
export interface ApplyPopupAnchor {
    left: number;
    right: number;
    top: number;
    bottom: number;
}

interface ApplyPopupProps {
    data: ApplyPopupData;
    anchor: ApplyPopupAnchor;
    onClose: () => void;
}

// ウィンドウの端との間隔
const WINDOW_MARGIN = 8;
const ANCHOR_GAP = 4;

const normalize = (text: string) => text.normalize('NFKC').toLowerCase();

const filterEffects = (effects: ApplyPopupEffect[], query: string) => {
    const text = normalize(query.trim());
    return effects.map((effect, effectIndex) => {
        const matches = normalize(effect.label).includes(text);
        return {
            ...effect,
            id: `apply-popup-effect-${effectIndex}`,
            items: effect.items
                .map((item, index) => ({ ...item, id: `apply-popup-item-${effectIndex}-${index}` }))
                .filter(item => matches || normalize(item.label).includes(text))
        };
    }).filter(effect => effect.items.length > 0);
}

const getEnabledItems = (effects: ReturnType<typeof filterEffects>) =>
    effects.map(effect => effect.items.filter(item => item.enabled)).reduce((a, b) => a.concat(b), []);

// カーブを適用するパラメータを選ぶポップアップ
const ApplyPopup: React.FC<ApplyPopupProps> = ({ data, anchor, onClose }) => {
    const dialog = React.useRef<HTMLDialogElement>(null);
    const [query, setQuery] = React.useState('');
    const [activeId, setActiveId] = React.useState<string | null>(null);
    const effects = React.useMemo(() => filterEffects(data.effects, query), [data, query]);
    const enabledItems = getEnabledItems(effects);

    React.useLayoutEffect(() => {
        const element = dialog.current!;
        element.showModal();
        const { width, height } = element.getBoundingClientRect();
        const left = (anchor.left + anchor.right - width) / 2;
        const maxLeft = window.innerWidth - WINDOW_MARGIN - width;
        const maxTop = window.innerHeight - WINDOW_MARGIN - height;
        const below = anchor.bottom + ANCHOR_GAP;
        const above = anchor.top - ANCHOR_GAP - height;
        // 下にも上にも収まらなければ、開いた場所に重ねる
        const top = below > maxTop && above >= WINDOW_MARGIN ? above : Math.min(below, maxTop);
        element.style.left = `${Math.max(Math.min(left, maxLeft), WINDOW_MARGIN)}px`;
        element.style.top = `${Math.max(top, WINDOW_MARGIN)}px`;
        // 検索で項目が減っても、大きさを変えない
        element.style.height = `${height}px`;
    }, []);

    React.useEffect(() => {
        const close = () => dialog.current?.close();
        let timer: number | undefined;
        const onBlur = () => {
            // フォーカスがすぐに戻ってくる場合は閉じない
            window.clearTimeout(timer);
            timer = window.setTimeout(() => {
                if (!document.hasFocus()) {
                    close();
                }
            }, 100);
        }
        window.addEventListener('blur', onBlur);
        window.addEventListener('resize', close);
        return () => {
            window.clearTimeout(timer);
            window.removeEventListener('blur', onBlur);
            window.removeEventListener('resize', close);
        };
    }, []);

    const apply = (item: ApplyPopupItem) => {
        window.chrome.webview.postMessage({
            command: 'ApplyToTrack',
            curveId: data.curveId,
            target: item.target
        });
        dialog.current?.close();
    }

    const moveActive = (step: 1 | -1) => {
        const count = enabledItems.length;
        if (count === 0) {
            return;
        }
        const index = enabledItems.findIndex(item => item.id === activeId);
        const next = index < 0 ? (step > 0 ? 0 : count - 1) : (index + step + count) % count;
        setActiveId(enabledItems[next].id);
        document.getElementById(enabledItems[next].id)?.scrollIntoView({ block: 'nearest' });
    }

    const onQueryChange = (event: React.ChangeEvent<HTMLInputElement>) => {
        const query = event.target.value;
        const items = getEnabledItems(filterEffects(data.effects, query));
        setQuery(query);
        setActiveId(query.trim() ? items[0]?.id ?? null : null);
    }

    const onKeyDown = (event: React.KeyboardEvent) => {
        // グラフのショートカットキーを動作させない
        event.stopPropagation();
        if (event.nativeEvent.isComposing) {
            return;
        }
        switch (event.key) {
            case 'ArrowDown':
                moveActive(1);
                break;

            case 'ArrowUp':
                moveActive(-1);
                break;

            case 'Tab':
                moveActive(event.shiftKey ? -1 : 1);
                break;

            case 'Enter':
                const item = enabledItems.find(item => item.id === activeId);
                // ボタンを押したEnterキーが押されたままでも、適用しない
                if (item && !event.repeat) {
                    apply(item);
                }
                break;

            default:
                return;
        }
        event.preventDefault();
    }

    const onMouseDown = (event: React.MouseEvent) => {
        // ダブルクリックの2回目は、ポップアップを開いた操作の続きとみなす
        if (event.target === dialog.current && event.detail === 1) {
            dialog.current?.close();
        }
        // 検索欄にフォーカスを残す
        if (!(event.target instanceof HTMLInputElement)) {
            event.preventDefault();
        }
        event.stopPropagation();
    }

    const renderItems = () => effects.map(effect => (
        <div key={effect.id} role='group' aria-labelledby={effect.id}>
            <div className='apply-popup-effect' id={effect.id} title={effect.label}>
                <span className='apply-popup-label'>{effect.label}</span>
                {effect.locked && <FontAwesomeIcon icon={faLock} size='xs'/>}
            </div>
            {effect.items.map(item => (
                <div
                    key={item.id}
                    id={item.id}
                    className={`apply-popup-item${item.id === activeId ? ' active' : ''}`}
                    role='option'
                    aria-selected={item.id === activeId}
                    aria-checked={item.applied}
                    aria-disabled={!item.enabled}
                    title={item.label}
                    onMouseMove={() => setActiveId(item.enabled ? item.id : null)}
                    onClick={event => {
                        if (item.enabled && event.detail === 1) {
                            apply(item);
                        }
                    }}
                >
                    <span className='apply-popup-check'>
                        {item.applied && <FontAwesomeIcon icon={faCheck} size='sm'/>}
                    </span>
                    <span className='apply-popup-label'>{item.label}</span>
                </div>
            ))}
        </div>
    ));

    return (
        <dialog
            className='apply-popup'
            ref={dialog}
            aria-label={window.stringTable['WordApply']}
            onKeyDown={onKeyDown}
            onMouseDown={onMouseDown}
            onClose={onClose}
        >
            <div className='apply-popup-body'>
                {data.name !== null &&
                    <div className='apply-popup-title' title={data.name}>
                        {`${window.stringTable['WordApply']}: ${data.name}`}
                    </div>
                }
                {data.effects.length === 0 ?
                    <div className='apply-popup-message'>
                        {window.stringTable[data.hasSelection ? 'LabelNoApplicableTrack' : 'LabelNoSelectedObject']}
                    </div>
                :
                    <>
                        <div className='apply-popup-search'>
                            <FontAwesomeIcon icon={faMagnifyingGlass} size='sm'/>
                            <input
                                type='text'
                                autoComplete='off'
                                spellCheck={false}
                                role='combobox'
                                aria-expanded={true}
                                aria-controls='apply-popup-list'
                                aria-activedescendant={activeId ?? undefined}
                                placeholder={window.stringTable['LabelSearchTracks']}
                                value={query}
                                onChange={onQueryChange}
                            />
                        </div>
                        <div className='apply-popup-list' id='apply-popup-list' role='listbox' onMouseLeave={() => setActiveId(null)}>
                            {effects.length > 0 ? renderItems() :
                                <div className='apply-popup-message'>
                                    {window.stringTable['LabelNoMatchingTrack']}
                                </div>
                            }
                        </div>
                    </>
                }
            </div>
        </dialog>
    );
}

export default ApplyPopup;
