import { botProfileForms } from './bot-profile.js';
import { playForms } from './dj.js';
import { logTypes } from './logs.js';
import { newItem } from './registry-editor.js';
import { signalPresetForms } from './signal-presets.js';
import { trackForms } from './tracks.js';

export const guildTabs = [
    { id: 'status', label: 'Status' },
    { id: 'radio', label: 'Radio' },
    { id: 'messagers', label: 'Messagers' },
    { id: 'bot-profile', label: 'Bot profile' },
    { id: 'logs', label: 'Logs' },
];

export const statusTabs = [
    { id: 'overview', label: 'Overview' },
    { id: 'visualizer', label: 'Visualizer' },
    { id: 'waveform', label: 'Waveform' },
];

export const radioTabs = [
    { id: 'play', label: 'Play' },
    { id: 'tracks', label: 'Tracks' },
    { id: 'signal-preset', label: 'Signal preset' },
    { id: 'channel-status', label: 'Channel status' },
    { id: 'announcements', label: 'Announcements' },
];

const subtabs = { status: statusTabs, radio: radioTabs };

const editors = {
    'dj-configs': 'openDjConfigEditor',
    playlists: 'openPlaylistEditor',
    schedules: 'openScheduleEditor',
    'signal-presets': 'openPresetEditor',
    'tts-encodings': 'openTtsEncodingEditor',
};

function parseRoute(hash) {
    const [view, kind, ...rest] = hash.replace(/^#\/?/, '').split('/');
    const name = rest.join('/');
    if (view !== 'edit') {
        const guild = /^\d+$/.test(kind ?? '');
        const tab = guildTabs.some((candidate) => candidate.id === rest[0]) ? rest[0] : 'status';
        const sections = subtabs[tab] ?? [];
        const subtab = sections.some((candidate) => candidate.id === rest[1]) ? rest[1] : sections[0]?.id;
        const logType = logTypes.some((candidate) => candidate.id === rest[1]) ? rest[1] : 'dj';
        return {
            view: 'live',
            kind: null,
            name: guild ? kind : null,
            tab: guild ? tab : null,
            subtab: guild ? (subtab ?? null) : null,
            logType: guild && tab === 'logs' ? logType : null,
        };
    }
    if (Object.hasOwn(editors, kind) && /^([\w-]+|\+new)$/.test(name)) {
        return { view, kind, name };
    }
    if (kind === 'files' && (name === '' || /^(?!\.+(\/|$))[\w.-]+(\/(?!\.+(\/|$))[\w.-]+)*$/.test(name))) {
        return { view, kind, name };
    }
    return { view, kind: null, name: null };
}

function routeHash({ view, kind, name, tab, subtab, logType }) {
    if (tab) {
        const section = subtab ?? logType;
        return `#/${view}/${name}/${tab}${section ? `/${section}` : ''}`;
    }
    if (kind) {
        return `#/${view}/${kind}/${name}`;
    }
    return name ? `#/${view}/${name}` : `#/${view}`;
}

export function router() {
    return {
        route: { view: null, kind: null, name: null, tab: null, subtab: null, logType: null },
        newItem,
        guildTabs,
        subtabs,

        initRouter() {
            window.addEventListener('hashchange', () => this.followHash());
            window.addEventListener('beforeunload', (event) => {
                if (this.hasUnsavedDrafts()) {
                    event.preventDefault();
                }
            });
            this.followHash();
        },

        followHash() {
            const previous = this.route;
            this.route = parseRoute(window.location.hash);
            const hash = routeHash(this.route);
            if (window.location.hash !== hash) {
                history.replaceState(null, '', hash);
            }

            if (this.route.view !== 'edit') {
                if (
                    previous.name !== this.route.name ||
                    previous.tab !== this.route.tab ||
                    previous.subtab !== this.route.subtab
                ) {
                    Object.assign(this, playForms(), trackForms(), signalPresetForms(), botProfileForms());
                    this.enterGuildTab();
                }
                if (previous.name !== this.route.name || previous.logType !== this.route.logType) {
                    this.logResult = null;
                    if (this.route.tab === 'logs') {
                        this.loadLatestLogs();
                    }
                }
                return;
            }
            if (previous.view !== 'edit') {
                this.loadDjConfigPlaylists();
            }
            if (!this.isSelected('playlists', newItem)) {
                this.playlistCreateFor = null;
            }
            if (this.route.kind === 'files') {
                this.openFileBrowserPage(this.route.name);
            } else if (this.route.kind) {
                this[editors[this.route.kind]](this.route.name === newItem ? null : this.route.name);
            }
        },

        replaceRoute(route) {
            this.route = route;
            history.replaceState(null, '', routeHash(route));
        },

        navigate(hash) {
            window.location.hash = hash;
        },

        openItem(kind, name) {
            this.navigate(routeHash({ view: 'edit', kind, name }));
        },

        openGuild(guildId, tab = 'status', subtab = null) {
            this.navigate(routeHash({ view: 'live', kind: null, name: guildId, tab, subtab }));
        },

        enterGuildTab() {
            if (this.route.subtab === 'announcements') {
                this.loadAnnouncementOptions();
            } else if (this.route.tab === 'messagers') {
                this.loadGames();
            } else if (this.route.tab === 'bot-profile') {
                this.loadBotProfile(this.route.name);
            }
        },

        currentGuild() {
            return this.guilds.find((guild) => guild.guild_id === this.route.name);
        },

        isSelected(kind, name) {
            return this.route.kind === kind && this.route.name === name;
        },

        isConfigExpanded(config) {
            return (
                this.isSelected('dj-configs', config) ||
                (this.route.kind === 'playlists' && (this.djConfigPlaylists[config] ?? []).includes(this.route.name))
            );
        },
    };
}
