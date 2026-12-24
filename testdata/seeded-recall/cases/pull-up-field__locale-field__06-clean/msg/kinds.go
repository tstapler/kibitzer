package msg

type EmailMsg struct {
	Base
	Subject string
}

type PushMsg struct {
	Base
	Badge int
}
