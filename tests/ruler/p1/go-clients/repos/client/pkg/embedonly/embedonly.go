// Package embedonly: the tagged field is promoted from an embedded struct type.
package embedonly

import (
	"fmt"
	"net/http"

	"example.com/client/config"
)

type Client struct {
	BaseURL    string
	HTTPClient *http.Client
}

func NewClient(cfg *config.Config) *Client {
	return &Client{
		BaseURL:    cfg.PortalHost,
		HTTPClient: &http.Client{},
	}
}

func (c *Client) doRequest(method, path string) error {
	url := fmt.Sprintf("%s%s", c.BaseURL, path)
	req, err := http.NewRequest(method, url, nil)
	if err != nil {
		return err
	}
	_, err = c.HTTPClient.Do(req)
	return err
}

func (c *Client) ListOrders() error {
	return c.doRequest("GET", "/embed/orders")
}
