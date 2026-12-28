import {
    addStep,
    blankAnswer,
    blankChoice,
    blankDialogue,
    blankTyped,
    dialogueFromServer,
    dialogueToServer,
    endsConversation,
    hasStep,
    stepChanges,
    stepErrors,
    stepLabel,
} from './dialogue-editor-steps.js';
import { dialogueGraphState } from './dialogue-graph.js';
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
        const title = `Step: ${stepLabel(form.steps, step)}`;
        const path = ['steps', index];
        const { typed } = step;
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
    changes: stepChanges,
    formErrors,
    copyErrors: formErrors,
});

export function dialogueEditorState() {
    return {
        ...dialogueEditor.state(),
        ...dialogueEditor.methods,
        ...dialogueGraphState(),

        // The parts of the game editor read and change `gameForm`.
        dialogueAsGame: () => ({
            get gameForm() {
                return this.dialogueForm;
            },
        }),

        dialogueStepLabel(step) {
            return stepLabel(this.dialogueForm.steps, step);
        },

        stepTextId(step) {
            return `step-text-${this.gameRowKey(step)}`;
        },

        addDialogueStep() {
            addStep(this.dialogueForm);
            this.focusNewDialogueStep();
        },

        focusNewDialogueStep() {
            const step = this.dialogueForm.steps.at(-1);
            this.pickNewDialogueStep(step);
            this.focusWhenShown(`#${this.stepTextId(step)}`);
        },

        hasDialogueStep(id) {
            return hasStep(this.dialogueForm, id);
        },

        endsDialogue: endsConversation,

        // The option for a new step has no id.
        setNextStep(exit, id) {
            if (id === '') {
                exit.goto = addStep(this.dialogueForm);
                this.focusNewDialogueStep();
            } else {
                exit.goto = id;
            }
        },

        addDialogueChoice(step) {
            step.choices.push(blankChoice(step.choices));
        },

        addTypedAnswer(step) {
            step.typed = blankTyped();
        },

        addAnswer(typed) {
            typed.answers.push(blankAnswer());
        },
    };
}
