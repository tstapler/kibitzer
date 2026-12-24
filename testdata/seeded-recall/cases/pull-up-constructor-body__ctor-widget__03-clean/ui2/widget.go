package ui2

type Widget struct {
	ID      string
	Visible bool
	Enabled bool
}

func newWidget(id string) Widget { return Widget{ID: id, Visible: true, Enabled: true} }
