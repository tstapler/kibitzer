package notify

import (
	"fmt"
)

type Email struct{ To, Subject string }
type SMS struct{ Number string }
type Push struct{ Device string }
type Slack struct{ Channel string }
type Webhook struct{ URL string }

func Format(v any) string {
	switch n := v.(type) {
	case Email:
		return fmt.Sprintf("mail to %s: %s", n.To, n.Subject)
	case SMS:
		return "sms " + n.Number
	case Push:
		return "push " + n.Device
	case Slack:
		return "slack #" + n.Channel
	case Webhook:
		return "POST " + n.URL
	default:
		return ""
	}
}
