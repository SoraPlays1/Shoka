/** Small questions: confirm something, or type a name. */
export interface Question {
  title: string;
  text?: string;
  yes: string;
  /** What backing out is called, if not "Cancel". */
  no?: string;
  danger?: boolean;
  /** Shows a text box starting with this. */
  input?: string;
  placeholder?: string;
  /** Shows a checkbox with this label. */
  option?: string;
}

export interface Answer {
  text: string;
  checked: boolean;
}

export const asking = $state<{ question: Question | null; answer: (a: Answer | null) => void }>({ question: null, answer: () => {} });

/** Resolves to null when the reader backs out. */
export function ask(question: Question): Promise<Answer | null> {
  asking.answer(null);
  return new Promise((done) => {
    asking.answer = (a) => {
      asking.question = null;
      asking.answer = () => {};
      done(a);
    };
    asking.question = question;
  });
}
