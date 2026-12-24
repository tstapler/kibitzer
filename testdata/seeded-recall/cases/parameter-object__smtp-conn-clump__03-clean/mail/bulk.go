package mail

func SendAll(s Server, tos []string, body string) error {
	for _, t := range tos {
		if err := Send(s, t, body); err != nil {
			return err
		}
	}
	return nil
}
