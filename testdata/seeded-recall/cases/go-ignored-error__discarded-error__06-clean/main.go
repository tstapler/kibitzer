package audit

import (
	"encoding/json"
	"fmt"
	"io"
	"time"
)

type Event struct {
	Actor  string
	Action string
	Meta   map[string]any
}

type Logger struct{ out io.Writer }

func (l *Logger) Record(ev Event) error {
	enc, err := json.Marshal(ev)
	if err != nil {
		return fmt.Errorf("encode audit event: %w", err)
	}
	_, err = fmt.Fprintf(l.out, "%s %s\n", time.Now().UTC().Format(time.RFC3339), enc)
	return err
}
