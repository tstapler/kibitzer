package notify

import (
	"fmt"
)

type Variant interface {
	Format() string
}

type Email struct{ To, Subject string }
type SMS struct{ Number string }
type Push struct{ Device string }
type Slack struct{ Channel string }
type Webhook struct{ URL string }

func (n Email) Format() string {
	return fmt.Sprintf("mail to %s: %s", n.To, n.Subject)
}

func (n SMS) Format() string {
	return "sms " + n.Number
}

func (n Push) Format() string {
	return "push " + n.Device
}

func (n Slack) Format() string {
	return "slack #" + n.Channel
}

func (n Webhook) Format() string {
	return "POST " + n.URL
}

func Apply(v Variant) string {
	return v.Format()
}
