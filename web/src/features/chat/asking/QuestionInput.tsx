import { ChoiceInput } from "./ChoiceInput";
import {
  ColorInput,
  DateRangeInput,
  MomentInput,
  NumberInput,
  SliderInput,
  TextInput,
} from "./FieldInputs";
import { FileInput } from "./FileInput";
import { RankingInput } from "./RankingInput";
import { PhotoInput } from "./PhotoInput";
import type { PhotoLine } from "./photos";
import type { Presentation } from "./types";
import type { WidgetProps } from "./widget";

type Props = WidgetProps & {
  readonly deviceKey: string;
  /** The bot's latest screenshot as a `data:` URL, if this page has one. */
  readonly screenshot?: string | undefined;
  readonly presentation: Presentation;
  /** For a question answered with photos, which the card keeps. */
  readonly photos?: PhotoLine | undefined;
};

function Widget(props: Props) {
  const { question, answer, onChange, presentation } = props;
  const shared = { question, answer, onChange };
  switch (question.type) {
    case "single_select":
    case "multi_select":
    case "boolean":
    case "image_select":
    case "entity_select":
      return <ChoiceInput {...props} />;
    case "text":
    case "textarea":
    case "location":
      return <TextInput {...shared} presentation={presentation} />;
    case "number":
      return <NumberInput {...shared} />;
    case "slider":
      return <SliderInput {...shared} />;
    case "date":
    case "time":
    case "datetime":
      return <MomentInput {...shared} />;
    case "date_range":
      return <DateRangeInput {...shared} />;
    case "ranking":
      return <RankingInput {...shared} />;
    case "color":
      return <ColorInput {...shared} />;
    case "file":
      return <FileInput {...shared} />;
    case "photo":
      return props.photos === undefined ? null : (
        <PhotoInput question={question} answer={answer} field={props.photos} />
      );
  }
}

/**
 * The input for one question of a bot, by its type. It shows only what the
 * user enters; the card around it has the title, the reason, the other ways
 * to answer, and what is wrong with an answer. Another question starts anew.
 */
export function QuestionInput(props: Props) {
  return <Widget key={props.question.id} {...props} />;
}
