import Alpine from 'alpinejs';
import { activity, modals as activityModals } from './activity.js';
import './audio-stream.js';
import { botProfile, modals as botProfileModals } from './bot-profile.js';
import { channels, modals as channelsModals } from './channels.js';
import './chip-input.js';
import { connection } from './connection.js';
import { dialogueEditorState } from './dialogue-editor.js';
import { dj } from './dj.js';
import { djConfigs } from './dj-configs.js';
import { editTree } from './edit-layout.js';
import { fileBrowser, modals as fileBrowserModals } from './file-browser.js';
import { gameEditorState } from './game-editor.js';
import { games } from './games.js';
import { hiddenMessage } from './hidden-message.js';
import { logs } from './logs.js';
import { modalMethods, modals } from './modal.js';
import { playlists } from './playlists.js';
import { drafts } from './registry-editor.js';
import { router } from './router.js';
import { actionMethods } from './run-action.js';
import { schedules } from './schedules.js';
import './signal-chain-editor.js';
import { signalPresets } from './signal-presets.js';
import { toasts } from './toasts.js';
import { tracks } from './tracks.js';
import { ttsEncodings } from './tts-encodings.js';
import { uploads } from './uploads.js';
import { visualizer } from './visualizer.js';
import { waveform } from './waveform.js';
import { weightSliders } from './weights.js';

Object.assign(modals, activityModals, botProfileModals, channelsModals, fileBrowserModals);

function botPortal() {
    return {
        ...connection(),
        ...router(),
        ...dj(),
        ...tracks(),
        ...signalPresets(),
        ...playlists(),
        ...ttsEncodings(),
        ...weightSliders(),
        ...djConfigs(),
        ...schedules(),
        ...gameEditorState(),
        ...dialogueEditorState(),
        ...editTree(),
        ...drafts(),
        ...fileBrowser(),
        ...uploads(),
        ...botProfile(),
        ...activity(),
        ...channels(),
        ...games(),
        ...hiddenMessage(),
        ...logs(),
        ...visualizer(),
        ...waveform(),
        ...toasts(),
        ...actionMethods(),
        ...modalMethods,
    };
}

window.botPortal = botPortal;
window.Alpine = Alpine;
Alpine.start();
