import React from 'react';
import CurveListItem from '../components/curve_list_item';
import { editor, preset } from '../interface';


interface PresetItemProps {
    width: number;
    curveId: number;
    collectionId: number;
    name: string;
    date: number | null;
}

const PresetItem: React.FC<PresetItemProps> = React.memo((props: PresetItemProps) => {
    const getPresetTitle = () => {
        const name = props.name;
        const typeName = editor.getCurveDispName(props.curveId);
        const collectionName = preset.getCollectionName(props.collectionId);
        let result = `${name}\n${window.stringTable['WordType']}: ${typeName}\n${window.stringTable['WordCollection']}: ${collectionName}`;
        if (props.date) {
            const date = new Date(props.date * 1000);
            result += `\n${window.stringTable['TooltipCreatedAt']}: ${date.toLocaleString()}`;
        }
        return result;
    }

    const onMouseDown = (event: React.MouseEvent) => {
        if (event.button === 2) {
            window.chrome.webview.postMessage({
                command: 'ContextMenuPresetItem',
                curveId: props.curveId
            });
            event.stopPropagation();
        }
    }

    const onDoubleClick = (event: React.MouseEvent) => {
        window.chrome.webview.postMessage({
            command: 'ApplyPreset',
            curveId: props.curveId
        });
    }

    return (
        <CurveListItem
            width={props.width}
            curveId={props.curveId}
            label={props.name}
            title={getPresetTitle()}
            onMouseDown={onMouseDown}
            onDoubleClick={onDoubleClick}
        />
    );
});

export default PresetItem;