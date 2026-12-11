import { apiRequest, bodyOrStatus } from './api.js';
import { newItem, registryEditor } from './registry-editor.js';
import { clone, liveEdits } from './signal-chain.js';

export const signalPresetForms = () => ({
    signalPresetSetting: 'manual',
    signalPresetName: '',
    signalPresetFade: null,
    signalPresetDuration: null,
    guildEditor: null,
    liveSent: null,
});

const kind = 'signal-presets';

const presetEditor = registryEditor({
    path: '/api/signal-presets',
    prefix: 'preset',
    flagsDefaults: true,
    nameInput: 'chain-new-name',
    list: 'presets',
    kind,
    label: 'signal preset',
    toForm: (name, preset) => ({ name, sources: clone(preset.sources ?? []), effects: clone(preset.effects ?? []) }),
    toBody: (form) => ({ sources: clone(form.sources), effects: clone(form.effects) }),
    blankForm: () => ({ name: '', sources: [], effects: [] }),
});

export function signalPresets() {
    return {
        ...presetEditor.state(),
        ...presetEditor.methods,
        ...signalPresetForms(),
        signalPresetSaving: false,

        openGuildEditor(guild) {
            const { name, sources, effects } = guild.signal_preset.parameters;
            const form = { name, sources: clone(sources ?? []), effects: clone(effects ?? []) };
            this.guildEditor = { saved: clone(form), form };
            this.liveSent = null;
            this.saveAsName = null;
        },

        closeGuildEditor() {
            this.guildEditor = null;
            this.liveSent = null;
            this.saveAsName = null;
        },

        resetLive() {
            this.liveSent = null;
        },

        liveEditFailed() {
            this.liveSent = null;
        },

        syncLive(effects) {
            const guild = this.currentGuild();
            if (!guild) {
                return;
            }
            const before = this.liveSent ?? guild.signal_preset.parameters.effects ?? [];
            const edits = liveEdits('effects', before, effects);
            const delivered = edits.length === 0 || this.sendLiveEdits(guild.guild_id, edits);
            this.liveSent = delivered ? clone(effects) : before;
        },

        async overwriteGuildPreset() {
            const editor = this.guildEditor;
            const name = editor.form.name;
            if (!confirm(`Overwrite signal preset ${name} with these edits?`)) {
                return;
            }
            await this.runAction({
                saving: 'presetEditorSaving',
                label: 'saving signal preset',
                request: () =>
                    apiRequest(`/api/signal-presets/${encodeURIComponent(name)}`, {
                        method: 'PUT',
                        body: { sources: clone(editor.form.sources), effects: clone(editor.form.effects) },
                        errorMessage: bodyOrStatus,
                    }),
                onSuccess: () => {
                    editor.saved = clone(editor.form);
                },
                success: `Signal preset ${name} saved`,
                failure: 'Failed to save signal preset',
            });
        },

        async saveGuildPresetAs() {
            const editor = this.guildEditor;
            const name = this.saveAsName;
            await this.runAction({
                saving: 'presetEditorSaving',
                label: `saving signal preset as ${name}`,
                request: () =>
                    apiRequest(`/api/signal-presets/${encodeURIComponent(name)}`, {
                        method: 'POST',
                        body: { sources: clone(editor.form.sources), effects: clone(editor.form.effects) },
                        errorMessage: bodyOrStatus,
                    }),
                onSuccess: async () => {
                    editor.saved = clone(editor.form);
                    this.saveAsName = null;
                    await this.loadPresets();
                },
                success: `Signal preset saved as ${name}`,
                failure: `Failed to save signal preset as ${name}`,
            });
        },

        guildChain() {
            const app = this;
            return {
                picker: false,
                reviews: false,
                live: true,
                reviewing: false,
                isNew: false,
                get name() {
                    return app.guildEditor?.form.name;
                },
                get draft() {
                    return app.guildEditor ?? undefined;
                },
                get saving() {
                    return app.presetEditorSaving;
                },
                get names() {
                    return app.presets;
                },
                get saveAsName() {
                    return app.saveAsName;
                },
                set saveAsName(value) {
                    app.saveAsName = value;
                },
                syncLive: (effects) => app.syncLive(effects),
                resetLive: () => app.resetLive(),
                focusWhenShown: (selector) => app.focusWhenShown(selector),
                openSaveAs: () => app.openSaveAs(kind, `${app.guildEditor.form.name}_copy`),
                saveAsError: () => app.saveAsError(kind),
                saveAs: () => app.saveGuildPresetAs(),
                isDefault: (name) => app.isDefault(kind, name),
                save: () => app.overwriteGuildPreset(),
            };
        },

        presetChain() {
            const app = this;
            return {
                picker: true,
                reviews: true,
                live: false,
                get name() {
                    return app.route.name;
                },
                get draft() {
                    return app.route.kind === kind && !app.presetEditorLoading
                        ? app.drafts[kind][app.route.name]
                        : undefined;
                },
                get isNew() {
                    return app.route.name === newItem;
                },
                get saving() {
                    return app.presetEditorSaving;
                },
                get names() {
                    return app.presets;
                },
                get reviewing() {
                    return app.draftReviewing;
                },
                set reviewing(value) {
                    app.draftReviewing = value;
                },
                get saveAsName() {
                    return app.saveAsName;
                },
                set saveAsName(value) {
                    app.saveAsName = value;
                },
                focusWhenShown: (selector) => app.focusWhenShown(selector),
                openSaveAs: () => app.openSaveAs(kind),
                saveAsError: () => app.saveAsError(kind),
                saveAs: () => app.saveAs(kind),
                isDefault: (name) => app.isDefault(kind, name),
                open: (name) => app.openItem(kind, name),
                save: () => app.applyDraft(kind),
            };
        },

        async revertSignalPreset(guildId) {
            await this.runAction({
                saving: 'signalPresetSaving',
                label: 'reverting signal preset',
                request: () =>
                    apiRequest(`/api/guilds/${guildId}/dj/signal-preset`, {
                        method: 'POST',
                        body: { tier: 'override', preset: null },
                    }),
                success: 'Signal preset reverted.',
                failure: 'Failed to revert signal preset',
            });
        },

        async changeSignalPreset() {
            const body = {
                tier: this.signalPresetSetting,
                preset: this.signalPresetName || null,
            };

            if (body.preset && this.signalPresetFade !== null && this.signalPresetFade !== '') {
                body.fade_duration = Number.parseFloat(this.signalPresetFade);
            }
            if (body.preset && this.signalPresetDuration !== null && this.signalPresetDuration !== '') {
                body.duration = Number.parseFloat(this.signalPresetDuration);
            }

            await this.runAction({
                saving: 'signalPresetSaving',
                label: 'changing signal preset',
                request: () =>
                    apiRequest(`/api/guilds/${this.route.name}/dj/signal-preset`, {
                        method: 'POST',
                        body,
                    }),
                success: 'Signal preset changed successfully!',
                failure: 'Failed to change signal preset',
            });
        },
    };
}
