import { activity, modals as activityModals } from './js/activity.js';
import './js/audio-stream.js';
import { botProfile, modals as botProfileModals } from './js/bot-profile.js';
import { channels, modals as channelsModals } from './js/channels.js';
import { connection } from './js/connection.js';
import { dj } from './js/dj.js';
import { djConfigs } from './js/dj-configs.js';
import { editTree } from './js/edit-layout.js';
import { fileBrowser, modals as fileBrowserModals } from './js/file-browser.js';
import { logs } from './js/logs.js';
import { modalMethods, modals } from './js/modal.js';
import { playlists } from './js/playlists.js';
import { drafts } from './js/registry-editor.js';
import { router } from './js/router.js';
import { actionMethods } from './js/run-action.js';
import './js/signal-chain-editor.js';
import { signalPresets } from './js/signal-presets.js';
import { toasts } from './js/toasts.js';
import { tracks } from './js/tracks.js';
import { uploads } from './js/uploads.js';
import { weightSliders } from './js/weights.js';

Object.assign(modals, activityModals, botProfileModals, channelsModals, fileBrowserModals);

function botPortal() {
    return {
        ...connection(),
        ...router(),
        ...dj(),
        ...tracks(),
        ...signalPresets(),
        ...playlists(),
        ...weightSliders(),
        ...djConfigs(),
        ...editTree(),
        ...drafts(),
        ...fileBrowser(),
        ...uploads(),
        ...botProfile(),
        ...activity(),
        ...channels(),
        ...logs(),
        ...toasts(),
        ...actionMethods(),
        ...modalMethods,
    };
}

window.botPortal = botPortal;
