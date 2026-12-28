import {
    addStep,
    blankAnswer,
    blankChoice,
    blankDialogue,
    blankTimeout,
    blankTyped,
    dialogueFromServer,
    dialogueToServer,
    hasStep,
    removeStep,
    stepErrors,
    typeStepName,
} from './dialogue-editor-steps.js';
import { reviewField, valueBlocks, formErrors as valueErrors } from './game-editor.js';
import { registryEditor } from './registry-editor.js';

const gotoField = reviewField('goto', 'Next step');

const answerBlocks = (answers, title, path) =>
    answers.map((row, index) => ({
        row,
        fields: [...('label' in row ? [reviewField('label', 'Button')] : []), gotoField],
        title: `${title} ${index + 1}`,
        path: [...path, index],
    }));

const blocks = (form) => [
    { row: form, fields: [reviewField('intro', 'Text above the Start button')], title: '', path: [] },
    ...valueBlocks(form),
    ...form.steps.flatMap((step, index) => {
        const title = `Step ${step.name}`;
        const path = ['steps', index];
        const { typed, timeout } = step;
        const typedPath = [...path, 'typed'];
        return [
            { row: step, fields: [reviewField('name', 'Name'), reviewField('text', 'Text')], title, path },
            ...answerBlocks(step.choices, `${title}, choice`, [...path, 'choices']),
            ...(typed
                ? [
                      {
                          row: typed,
                          fields: [
                              reviewField('label', 'Button'),
                              reviewField('no_match', 'Reply when nothing matches'),
                          ],
                          title: `${title}, typed answer`,
                          path: typedPath,
                      },
                      ...answerBlocks(typed.answers, `${title}, typed answer`, [...typedPath, 'answers']),
                  ]
                : []),
            ...(timeout
                ? [{ row: timeout, fields: [gotoField], title: `${title}, timeout`, path: [...path, 'timeout'] }]
                : []),
        ];
    }),
];

const formErrors = (form) => [...valueErrors(form), ...stepErrors(form)];

const dialogueEditor = registryEditor({
    path: '/api/dialogues',
    prefix: 'dialogue',
    flagsDefaults: true,
    nameInput: 'dialogue-editor-name',
    list: 'dialogueNames',
    kind: 'dialogues',
    label: 'dialogue',
    toForm: dialogueFromServer,
    toBody: dialogueToServer,
    blankForm: blankDialogue,
    blocks,
    formErrors,
    copyErrors: formErrors,
});

// No step can have this name, because names do not start with a space.
const newStep = ' new';

export function dialogueEditorState() {
    return {
        ...dialogueEditor.state(),
        ...dialogueEditor.methods,
        newStep,

        // The parts of the game editor read and change `gameForm`.
        dialogueAsGame: () => ({
            get gameForm() {
                return this.dialogueForm;
            },
        }),

        nameDialogueStep(step, text) {
            typeStepName(this.dialogueForm, step, text);
        },

        addDialogueStep() {
            addStep(this.dialogueForm);
        },

        removeDialogueStep(index) {
            removeStep(this.dialogueForm, index);
        },

        hasDialogueStep(name) {
            return hasStep(this.dialogueForm, name);
        },

        setNextStep(exit, name) {
            exit.goto = name === newStep ? addStep(this.dialogueForm) : name;
        },

        addDialogueChoice(step) {
            step.choices.push(blankChoice());
        },

        addTypedAnswer(step) {
            step.typed = blankTyped();
        },

        addAnswer(typed) {
            typed.answers.push(blankAnswer());
        },

        addStepTimeout(step) {
            step.timeout = blankTimeout();
        },
    };
}
