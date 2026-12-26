import type { ForumTag } from "../../lib/types";
import { ReactionEmoji } from "./ReactionEmoji";

export function TagLabel({ tag }: { tag: ForumTag }) {
  return (
    <>
      {tag.emoji && (
        <span className="mr-1 inline-block align-[-0.1em]">
          <ReactionEmoji value={tag.emoji} />
        </span>
      )}
      {tag.name}
    </>
  );
}
