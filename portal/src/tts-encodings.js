import { defaultTtsEncoding } from './form-fields.js';
import { registryEditor } from './registry-editor.js';

const ttsEncodingEditor = registryEditor({
    path: '/api/tts-encodings',
    prefix: 'ttsEncoding',
    flagsDefaults: true,
    list: 'ttsEncodings',
    kind: 'tts-encodings',
    label: 'TTS encoding',
    blankForm: () => ({ name: '' }),
});

export function ttsEncodings() {
    return {
        ...ttsEncodingEditor.state(),
        ...ttsEncodingEditor.methods,

        ttsEncodingNames() {
            return [defaultTtsEncoding, ...this.ttsEncodings];
        },
    };
}
