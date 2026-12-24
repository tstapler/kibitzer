package gui

type Widget struct{ Visible bool }

func (w *Widget) Show() { w.Visible = true }
