// 导航状态回调接口
// 对应 OsmAnd 的 INavigationUpdateReceiver

package com.ferrisnav.api;

/**
 * 导航状态变化回调（由 FerrisNav → 外部应用）。
 *
 * 当导航状态更新（距离变化、转向提示、到达等）时，
 * FerrisNav 通过此接口主动通知注册方。
 */
oneway interface INavigationCallback {

    /**
     * 导航状态更新（周期性）
     * @param stateJson 导航状态 JSON 字符串
     */
    void onNavigationUpdate(String stateJson);

    /**
     * 播报文案到达
     * @param text 播报文本
     */
    void onVoicePrompt(String text);

    /**
     * 导航结束
     * @param reason 结束原因：stopped / arrived / error
     */
    void onNavigationStopped(String reason);
}