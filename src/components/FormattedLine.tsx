import React from "react";

interface FormattedLineProps {
  text: string;
  onOpenLink?: (url: string) => void;
}

/**
 * Renders inline **bold** segments and [text](https://...) links safely as React nodes.
 * Preserves exact spacing and monospace character alignment.
 * 
 * TODO:
 * Consider using a more robust markdown parser.
 */
export const FormattedLine: React.FC<FormattedLineProps> = ({ text, onOpenLink }) => {
  const tokenRegex = /(\*\*[^*]+\*\*|\[[^\]]+\]\((https?:\/\/[^\s)]+)\))/g;
  const parts: React.ReactNode[] = [];
  let lastIndex = 0;
  let match: RegExpExecArray | null;
  let key = 0;

  while ((match = tokenRegex.exec(text)) !== null) {
    if (match.index > lastIndex) {
      parts.push(text.slice(lastIndex, match.index));
    }

    const token = match[0];
    if (token.startsWith("**") && token.endsWith("**")) {
      parts.push(
        <strong key={`b-${key++}`} className="xct-bold">
          {token.slice(2, -2)}
        </strong>
      );
    } else {
      const linkMatch = /^\[([^\]]+)\]\((https?:\/\/[^\s)]+)\)$/.exec(token);
      if (linkMatch) {
        const [, label, url] = linkMatch;
        parts.push(
          <a
            key={`a-${key++}`}
            href={url}
            className="xct-link"
            onClick={(e) => {
              if (onOpenLink) {
                e.preventDefault();
                onOpenLink(url);
              }
            }}
          >
            {label}
          </a>
        );
      } else {
        parts.push(token);
      }
    }

    lastIndex = match.index + token.length;
  }

  if (lastIndex < text.length) {
    parts.push(text.slice(lastIndex));
  }

  return <>{parts.length > 0 ? parts : " "}</>;
};