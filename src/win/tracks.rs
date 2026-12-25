//! AviUtl2で選択中のオブジェクトの、トラックバーの列挙と変更。

use std::collections::HashMap;

use aviutl2::config::get_language_text;
use aviutl2::generic::{
    EditSection, EditSectionError, EffectHandle, EffectType, GlobalEditHandle, ObjectHandle,
    ReadSection,
};

use crate::core::track::{EffectTracks, Movement, Selection, Track, TrackTarget, TrackValue};

type Result<T> = std::result::Result<T, EditSectionError>;

/// 選択中のオブジェクトのトラックバーを調べる。オブジェクトが選択されていなければ`None`を返す。
pub fn selected(handle: &GlobalEditHandle) -> Option<Selection> {
    if !handle.is_ready() {
        return None;
    }
    let result = handle.call_read_section(|section| {
        let objects = selected_objects(section)?;
        let Some(&object) = objects.first() else {
            return Ok(None);
        };
        Ok(Some(Selection {
            effects: effects(handle, section, object)?,
            objects: objects
                .into_iter()
                .map(|object| section.get_object_id(object))
                .collect::<Result<_>>()?,
        }))
    });
    match result {
        Ok(Ok(selection)) => selection,
        Ok(Err::<_, EditSectionError>(error)) => {
            log::error!("failed to list the tracks: {error}");
            None
        }
        Err(error) => {
            log::error!("failed to list the tracks: {error}");
            None
        }
    }
}

/// 選択中のオブジェクト。設定ウィンドウに表示しているオブジェクトを先頭にする。
fn selected_objects(section: &ReadSection) -> Result<Vec<ObjectHandle>> {
    let focused = section.get_focused_object()?;
    let mut objects: Vec<_> = focused.into_iter().collect();
    for object in section.get_selected_objects()? {
        if !objects.contains(&object) {
            objects.push(object);
        }
    }
    Ok(objects)
}

/// トラックバーを持つエフェクトを、オブジェクトが持つ順に返す。
fn effects(
    handle: &GlobalEditHandle,
    section: &ReadSection,
    object: ObjectHandle,
) -> Result<Vec<EffectTracks>> {
    let mut counts = HashMap::<String, usize>::new();
    let mut effects = Vec::new();
    for effect in section.get_effects(object)? {
        let name = section.get_effect_name(effect)?;
        let count = counts.entry(name.clone()).or_default();
        let index = *count;
        *count += 1;
        let items = handle.get_effect_items(&name).unwrap_or_else(|error| {
            log::warn!("failed to list the items of {name}: {error}");
            Vec::new()
        });
        let tracks: Vec<_> = items
            .into_iter()
            .filter_map(|item| track(section, effect, &name, item.name))
            .collect();
        if !tracks.is_empty() {
            effects.push(EffectTracks {
                label: effect_label(&name),
                is_output: section
                    .get_effect_type_flag(effect)
                    .is_ok_and(|(effect_type, _)| effect_type == EffectType::Output),
                locked: section.get_effect_lock(effect)?,
                name,
                index,
                tracks,
            });
        }
    }
    Ok(effects)
}

/// トラックバーでない項目では`None`を返す。
fn track(
    section: &ReadSection,
    effect: EffectHandle,
    effect_name: &str,
    name: String,
) -> Option<Track> {
    let info = section.get_effect_track_info(effect, &name).ok()?;
    let text = section.get_effect_item_value(effect, &name).ok()?;
    let value = TrackValue::parse(&text).or_else(|| {
        log::warn!("unknown track value of {effect_name}/{name}: {text}");
        None
    })?;
    Some(Track {
        label: get_language_text(effect_name, &name),
        applied: value.uses_curve_editor(),
        editable: !value.has_reference(),
        group: info
            .group_name
            .filter(|_| info.group_num > 1)
            .map(|group| (group, info.group_num)),
        name,
    })
}

/// 言語の設定に合わせたエフェクトの名前。
fn effect_label(name: &str) -> String {
    // 標準のエフェクトは`Effect`、プラグインのエフェクトはエフェクト名のセクションで定義される
    let label = get_language_text(name, name);
    if label == name {
        get_language_text("Effect", name)
    } else {
        label
    }
}

/// トラックバーの移動方法を変更し、変更できた数を返す。全体が1回の「元に戻す」の対象になる。
pub fn set_movement(handle: &GlobalEditHandle, target: TrackTarget, movement: Movement) -> usize {
    if !handle.is_ready() {
        return 0;
    }
    let result = handle.call_edit_section(move |section| {
        // 連動するトラックバーは1つ変更するとほかの値も変わりうるので、先にすべて読み取る
        let mut changes = Vec::new();
        // メニューを表示している間に、選択が変わったりオブジェクトが削除されたりしていてもよいようにする
        for object in selected_objects(section)? {
            if target.objects.contains(&section.get_object_id(object)?) {
                changes.extend(object_changes(section, object, &target, &movement));
            }
        }
        let mut count = 0;
        for (effect, name, value) in changes {
            match section.set_effect_item_value(effect, name, &value) {
                Ok(()) => count += 1,
                Err(error) => log::error!("failed to set {name} to {value}: {error}"),
            }
        }
        Ok(count)
    });
    match result {
        Ok(Ok(count)) => count,
        Ok(Err::<_, EditSectionError>(error)) => {
            log::error!("failed to set the movement: {error}");
            0
        }
        Err(error) => {
            log::error!("failed to set the movement: {error}");
            0
        }
    }
}

/// 1つのオブジェクトで変更するトラックバーと、新しい設定値。
fn object_changes<'a>(
    section: &EditSection,
    object: ObjectHandle,
    target: &'a TrackTarget,
    movement: &Movement,
) -> Vec<(EffectHandle, &'a str, String)> {
    // 同じエフェクトを持たないオブジェクトも、一緒に選択されていることがある
    let Ok(effect) = section.find_effect(object, &target.effect, target.effect_index) else {
        return Vec::new();
    };
    if section.get_effect_lock(effect).unwrap_or(true) {
        return Vec::new();
    }
    let starts = match section.get_object_section_frames(object) {
        Ok(starts) => starts,
        Err(error) => {
            log::error!("failed to get the sections: {error}");
            return Vec::new();
        }
    };
    let new_value = |name: &str| {
        let text = section.get_effect_item_value(effect, name).ok()?;
        let value = TrackValue::parse(&text).filter(|value| !value.has_reference())?;
        value.with_movement(movement, starts.len(), |index| {
            let frame = *starts.get(index)? as f64;
            section.get_effect_track_value(effect, name, frame).ok()
        })
    };
    target
        .tracks
        .iter()
        .filter_map(|name| Some((effect, name.as_str(), new_value(name)?)))
        .collect()
}
