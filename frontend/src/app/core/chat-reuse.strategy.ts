import { Injectable } from '@angular/core';
import {
  ActivatedRouteSnapshot,
  BaseRouteReuseStrategy,
  DetachedRouteHandle,
} from '@angular/router';

/**
 * Keeps the chat view alive while another tab (Ustawienia, Pamięć, MCP) is open: a reply in
 * flight keeps its live text, reasoning and tool cards, and its event listeners keep running.
 */
@Injectable()
export class ChatReuseStrategy extends BaseRouteReuseStrategy {
  private chat: DetachedRouteHandle | null = null;

  private isChat(route: ActivatedRouteSnapshot): boolean {
    return route.routeConfig?.path === 'chat';
  }

  override shouldDetach(route: ActivatedRouteSnapshot): boolean {
    return this.isChat(route);
  }

  override store(route: ActivatedRouteSnapshot, handle: DetachedRouteHandle | null): void {
    if (this.isChat(route)) this.chat = handle;
  }

  override shouldAttach(route: ActivatedRouteSnapshot): boolean {
    return this.isChat(route) && this.chat !== null;
  }

  override retrieve(route: ActivatedRouteSnapshot): DetachedRouteHandle | null {
    return this.isChat(route) ? this.chat : null;
  }
}
