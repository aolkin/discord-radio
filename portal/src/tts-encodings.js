import { apiRequest, bodyOrStatus } from './api.js';
import {
    blankRow,
    convertObject,
    defaultTtsEncoding,
    fieldFromServer,
    fieldToServer,
    optionalText,
} from './form-fields.js';
import { registryEditor } from './registry-editor.js';

const kind = 'tts-encodings';

const pause = (key, label, value) => ({ key, label, type: 'number', step: 1, min: 0, default: value });

const settingsFields = [
    { key: 'case_sensitive', label: 'Case Sensitive', type: 'bool', default: 'false' },
    { key: 'hint_symbols', label: 'Hint Symbols', type: 'strings' },
    pause('encoded_character', 'Encoded Character', 125),
    pause('character', 'Message Character', 375),
    pause('word', 'Word', 0),
    pause('repeat', 'Repeat', 0),
    pause('before_terminator', 'Before Terminator', 0),
    optionalText('folder', 'Folder'),
    optionalText('character_terminator', 'Encoded Sequence Terminator'),
];

const caseField = settingsFields[0];
const hintField = settingsFields[1];
const pauseFields = settingsFields.slice(2, 7);
const folderField = settingsFields[7];
const terminatorField = settingsFields[8];

const characterFields = [
    { key: 'character', label: 'Encoded Character', type: 'text' },
    { key: 'file', label: 'File', type: 'text' },
];

const codeFields = [
    { key: 'character', label: 'Message Character', type: 'text' },
    { key: 'code', label: 'Encoded Sequence', type: 'text' },
];

const fileCheckDebounceMs = 400;

function folderPrefix(form, root) {
    const folder = form.settings.folder.trim();
    if (folder !== '') {
        return folder.endsWith('/') ? folder : `${folder}/`;
    }
    return form.name === '' || root === null ? '' : `${root}${form.name}/`;
}

const isSingleCharacter = (text) => Array.from(text).length === 1;

function toForm(name, encoding) {
    return {
        name,
        settings: convertObject(
            settingsFields,
            {
                case_sensitive: encoding.case_sensitive,
                hint_symbols: encoding.hint_symbols,
                folder: encoding.folder,
                character_terminator: encoding.character_terminator,
                ...encoding.pause_ms,
            },
            fieldFromServer,
        ),
        characters: Object.entries(encoding.character_set).map(([character, file]) => savedRow({ character, file })),
        codes: Object.entries(encoding.encoding).map(([character, code]) => savedRow({ character, code })),
    };
}

function savedRow(row) {
    return Object.defineProperty(row, 'savedCharacter', { value: row.character });
}

function savedPath(draft, path) {
    const [list, index, ...rest] = path;
    if (list !== 'characters' && list !== 'codes') {
        return path;
    }
    const row = draft.form[list][index];
    const saved = draft.saved[list];
    const byOrigin = saved.findIndex((candidate) => candidate.character === row?.savedCharacter);
    const savedIndex =
        byOrigin >= 0 ? byOrigin : saved.findIndex((candidate) => candidate.character === row?.character);
    return [list, savedIndex, ...rest];
}

function strippedCode(code, characters) {
    return Array.from(code)
        .filter((symbol) => !/\s/.test(symbol) || characters.includes(symbol))
        .join('');
}

function toBody(form) {
    const characters = form.characters.map((row) => row.character);
    const { case_sensitive, hint_symbols, folder, character_terminator, ...pauses } = convertObject(
        settingsFields,
        form.settings,
        fieldToServer,
    );
    return {
        case_sensitive: case_sensitive === true,
        hint_symbols,
        folder,
        character_terminator,
        pause_ms: pauses,
        character_set: Object.fromEntries(form.characters.map(({ character, file }) => [character, file])),
        encoding: Object.fromEntries(
            form.codes.map(({ character, code }) => [character, strippedCode(code, characters)]),
        ),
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
    if (duplicates(codeKeys).length > 0) {
        errors.push('Each encoded character must be unique');
    }
    if (
        form.codes.some(({ code }) =>
            Array.from(strippedCode(code, characters)).some((symbol) => !characters.includes(symbol)),
        )
    ) {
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
    savedPath,
});

export function ttsEncodings() {
    let fileCheckKey = null;
    let fileCheckTimer;

    return {
        ...ttsEncodingEditor.state(),
        ...ttsEncodingEditor.methods,
        ttsAudioRoot: null,
        ttsEncodingFileWarning: '',
        ttsEncodingCharacterFields: characterFields,
        ttsEncodingCodeFields: codeFields,
        ttsEncodingTerminatorFields: [terminatorField],
        ttsEncodingHintFields: [hintField],
        ttsEncodingPauseFields: pauseFields,

        ttsEncodingNames() {
            return [defaultTtsEncoding, ...this.ttsEncodings];
        },

        ttsEncodingGeneralFields() {
            return [
                {
                    ...folderField,
                    placeholder: folderPrefix(
                        { name: this.ttsEncodingForm.name, settings: { folder: '' } },
                        this.ttsAudioRoot,
                    ),
                },
                caseField,
            ];
        },

        ttsEncodingFolder() {
            return folderPrefix(this.ttsEncodingForm, this.ttsAudioRoot);
        },

        addTtsEncodingRow(list) {
            const fields = list === 'characters' ? characterFields : codeFields;
            this.ttsEncodingForm[list].push(blankRow(fields));
        },

        removeTtsEncodingRow(list, index) {
            this.ttsEncodingForm[list].splice(index, 1);
        },

        async loadTtsAudioRoot() {
            try {
                const response = await apiRequest('/api/tts-audio-root', { errorMessage: bodyOrStatus });
                this.ttsAudioRoot = (await response.json()).folder;
            } catch (error) {
                console.error('Failed to load the TTS audio folder:', error);
                this.showToast(`Failed to load the TTS audio folder: ${error.message}`, 'error');
            }
        },

        pickTtsEncodingFile(row, field = 'file') {
            const settings = this.ttsEncodingForm.settings;
            const folder = settings.folder.trim();
            if (folder !== '' && !folder.startsWith('s3://')) {
                settings.folder = `s3://${folder}`;
            }
            const prefix = this.ttsEncodingFolder();
            const browsePrefix = prefix.replace(/^s3:\/\//, '');
            this.openFileBrowser({
                mode: 'file',
                prefix: browsePrefix,
                onSelect: (key) => {
                    if (key.startsWith(browsePrefix)) {
                        row[field] = key.slice(browsePrefix.length);
                    } else {
                        this.showToast(`Pick a file inside ${prefix}`, 'error');
                    }
                },
            });
        },

        watchTtsEncodingFiles() {
            const active = this.route.view === 'edit' && this.route.kind === kind;
            const prefix = this.ttsEncodingFolder();
            const files = active
                ? [
                      ...new Set(
                          [
                              ...this.ttsEncodingForm.characters.map((row) => row.file),
                              this.ttsEncodingForm.settings.character_terminator,
                          ].filter(Boolean),
                      ),
                  ]
                : [];
            const key = active && prefix !== '' ? `${prefix}\n${JSON.stringify(files)}` : null;
            if (key === fileCheckKey) {
                return;
            }
            fileCheckKey = key;
            clearTimeout(fileCheckTimer);
            if (key === null) {
                this.ttsEncodingFileWarning = '';
                return;
            }
            fileCheckTimer = setTimeout(async () => {
                try {
                    const response = await apiRequest('/api/tts-audio-files', {
                        method: 'POST',
                        body: { folder: prefix, files },
                        errorMessage: bodyOrStatus,
                    });
                    const { missing_files: missing, invalid_files: invalid } = await response.json();
                    if (key === fileCheckKey) {
                        this.ttsEncodingFileWarning = [
                            missing.length > 0 ? `Missing: ${missing.join(', ')}.` : '',
                            invalid.length > 0 ? `Invalid: ${invalid.join(', ')}.` : '',
                        ]
                            .filter(Boolean)
                            .join(' ');
                    }
                } catch (error) {
                    if (key === fileCheckKey) {
                        this.ttsEncodingFileWarning = `Could not check: ${error.message}`;
                    }
                }
            }, fileCheckDebounceMs);
        },
    };
}
