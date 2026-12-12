import { apiRequest, bodyOrStatus } from './api.js';
import { blankRow, convertObject, defaultTtsEncoding, fieldFromServer, fieldToServer } from './form-fields.js';
import { registryEditor } from './registry-editor.js';

const kind = 'tts-encodings';

const pause = (key, label, value) => ({ key, label, type: 'number', step: 'any', min: 0, default: value });

const settingsFields = [
    { key: 'case_sensitive', label: 'Case Sensitive', type: 'bool', default: 'false' },
    pause('encoded_character_pause_seconds', 'Pause Between Encoded Characters (s)', 0.125),
    pause('character_pause_seconds', 'Pause Between Characters (s)', 0.375),
    { ...pause('word_pause_seconds', 'Pause Between Words (s)'), optional: true },
];

const characterFields = [
    { key: 'character', label: 'Character', type: 'text' },
    { key: 'file', label: 'File', type: 'text' },
];

const codeFields = [
    { key: 'character', label: 'Character', type: 'text' },
    { key: 'code', label: 'Code', type: 'text' },
];

const fileCheckDebounceMs = 400;

const folderPrefix = (name) => `tts/${name}/`;

const isSingleCharacter = (text) => Array.from(text).length === 1;

function toForm(name, encoding) {
    return {
        name,
        settings: convertObject(settingsFields, encoding, fieldFromServer),
        characters: Object.entries(encoding.character_set).map(([character, file]) => ({ character, file })),
        codes: Object.entries(encoding.encoding).map(([character, code]) => ({ character, code })),
    };
}

function toBody(form) {
    const settings = convertObject(settingsFields, form.settings, fieldToServer);
    return {
        ...settings,
        case_sensitive: settings.case_sensitive === true,
        character_set: Object.fromEntries(form.characters.map(({ character, file }) => [character, file])),
        encoding: Object.fromEntries(form.codes.map(({ character, code }) => [character, code])),
    };
}

function blankForm() {
    return { name: '', settings: blankRow(settingsFields), characters: [], codes: [] };
}

const settingsBlock = (form) => ({ row: form.settings, fields: settingsFields, label: 'Settings', path: ['settings'] });

function blocks(form) {
    return [
        settingsBlock(form),
        ...form.characters.map((row, index) => ({
            row,
            fields: characterFields,
            title: `Character ${index + 1}: ${row.character}`,
            path: ['characters', index],
        })),
        ...form.codes.map((row, index) => ({
            row,
            fields: codeFields,
            title: `Code ${index + 1}: ${row.character}`,
            path: ['codes', index],
        })),
    ];
}

function duplicates(keys) {
    return keys.filter((key, index) => key !== '' && keys.indexOf(key) !== index);
}

function formErrors(form) {
    const errors = [];
    if (form.name === defaultTtsEncoding) {
        errors.push(`${defaultTtsEncoding} is a built-in encoding`);
    }
    if (form.characters.length === 0) {
        errors.push('Add at least one character to the character set');
    }
    const characters = form.characters.map((row) => row.character);
    const codeKeys = form.codes.map((row) => row.character);
    if ([...characters, ...codeKeys].some((character) => character !== '' && !isSingleCharacter(character))) {
        errors.push('Each character must be a single character');
    }
    if (duplicates(characters).length > 0) {
        errors.push('Each character set character must be unique');
    }
    const foldedKeys = form.settings.case_sensitive === 'true' ? codeKeys : codeKeys.map((key) => key.toLowerCase());
    if (duplicates(foldedKeys).length > 0) {
        errors.push('Each encoded character must be unique');
    }
    if (form.codes.some(({ code }) => Array.from(code).some((symbol) => !characters.includes(symbol)))) {
        errors.push('Codes may only use characters from the character set');
    }
    return errors;
}

const ttsEncodingEditor = registryEditor({
    path: '/api/tts-encodings',
    prefix: 'ttsEncoding',
    flagsDefaults: true,
    nameInput: 'tts-encoding-editor-name',
    list: 'ttsEncodings',
    kind,
    label: 'TTS encoding',
    toForm,
    toBody,
    blankForm,
    blocks,
    formErrors,
});

export function ttsEncodings() {
    let fileCheckKey = null;
    let fileCheckTimer;

    return {
        ...ttsEncodingEditor.state(),
        ...ttsEncodingEditor.methods,
        ttsEncodingFileWarning: '',
        ttsEncodingCharacterFields: characterFields,
        ttsEncodingCodeFields: codeFields,

        ttsEncodingNames() {
            return [defaultTtsEncoding, ...this.ttsEncodings];
        },

        ttsEncodingSettingsBlocks() {
            return [settingsBlock(this.ttsEncodingForm)];
        },

        addTtsEncodingRow(list) {
            const fields = list === 'characters' ? characterFields : codeFields;
            this.ttsEncodingForm[list].push(blankRow(fields));
        },

        removeTtsEncodingRow(list, index) {
            this.ttsEncodingForm[list].splice(index, 1);
        },

        pickTtsEncodingFile(row) {
            const prefix = folderPrefix(this.ttsEncodingForm.name);
            this.openFileBrowser({
                mode: 'file',
                prefix,
                onSelect: (key) => {
                    if (key.startsWith(prefix)) {
                        row.file = key.slice(prefix.length);
                    } else {
                        this.showToast(`Pick a file inside ${prefix}`, 'error');
                    }
                },
            });
        },

        watchTtsEncodingFiles() {
            const active = this.route.view === 'edit' && this.route.kind === kind;
            const name = this.ttsEncodingForm.name;
            const files = active ? this.ttsEncodingForm.characters.map((row) => row.file).filter(Boolean) : [];
            const key = active && name !== '' ? `${name}\n${JSON.stringify(files)}` : null;
            if (key === fileCheckKey) {
                return;
            }
            fileCheckKey = key;
            clearTimeout(fileCheckTimer);
            if (key === null) {
                this.ttsEncodingFileWarning = '';
                return;
            }
            const prefix = folderPrefix(name);
            fileCheckTimer = setTimeout(async () => {
                const folders = [...new Set(files.map((file) => `${prefix}${file}`.replace(/[^/]*$/, '')))];
                try {
                    const listings = await Promise.all(
                        folders.map(async (folder) => {
                            const response = await apiRequest(`/api/files?prefix=${encodeURIComponent(folder)}`, {
                                errorMessage: bodyOrStatus,
                            });
                            return (await response.json()).files.map((file) => file.key);
                        }),
                    );
                    const present = new Set(listings.flat());
                    const missing = [...new Set(files)].filter((file) => !present.has(`${prefix}${file}`));
                    if (key === fileCheckKey) {
                        this.ttsEncodingFileWarning =
                            missing.length > 0 ? `${prefix} is missing ${missing.join(', ')}.` : '';
                    }
                } catch (error) {
                    if (key === fileCheckKey) {
                        this.ttsEncodingFileWarning = `Could not check ${prefix}: ${error.message}`;
                    }
                }
            }, fileCheckDebounceMs);
        },
    };
}
