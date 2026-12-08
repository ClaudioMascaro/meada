// Package literal1b: as literal1, and the format takes the base alone.
package literal1b

import (
	"context"
	"fmt"
	"net/http"
)

type Client struct {
	BaseURL    string
	HTTPClient *http.Client
}

func NewClient() *Client {
	return &Client{BaseURL: "http://literal1b.example.test", HTTPClient: &http.Client{}}
}

func (c *Client) Ping(ctx context.Context) error {
	url := fmt.Sprintf("%s/literal1b/ping", c.BaseURL)
	req, err := http.NewRequestWithContext(ctx, "GET", url, nil)
	if err != nil {
		return err
	}
	_, err = c.HTTPClient.Do(req)
	return err
}
