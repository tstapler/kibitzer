package mail

func SendAll(host string, port int, user, pass string, tos []string, body string) error {
	for _, t := range tos {
		if err := Send(host, port, user, pass, t, body); err != nil {
			return err
		}
	}
	return nil
}
