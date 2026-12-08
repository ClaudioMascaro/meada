// Package trimonly: the base and the path pass through strings.TrimSuffix and strings.TrimPrefix.
package trimonly

import (
	"fmt"
	"net/http"
	"strings"

	"example.com/client/config"
)

type Client struct {
	BaseURL    string
	HTTPClient *http.Client
}

func NewClient(cfg *config.Flat) *Client {
	return &Client{
		BaseURL:    cfg.Trim.Host,
		HTTPClient: &http.Client{},
	}
}

func (c *Client) doRequest(method, path string) error {
	baseURL := strings.TrimSuffix(c.BaseURL, "/")
	path = strings.TrimPrefix(path, "/")
	url := fmt.Sprintf("%s/%s", baseURL, path)
	req, err := http.NewRequest(method, url, nil)
	if err != nil {
		return err
	}
	_, err = c.HTTPClient.Do(req)
	return err
}

func (c *Client) ListOrders() error {
	return c.doRequest("GET", "/trim/orders")
}
