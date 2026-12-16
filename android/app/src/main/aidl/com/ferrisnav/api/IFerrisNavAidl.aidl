// FerrisNav AIDL 外部 API 接口
// 对标 OsmAnd AIDL（OsmAnd-api/src 101 个接口）
// 首批覆盖最核心的导航/搜索/状态接口

package com.ferrisnav.api;

import com.ferrisnav.api.INavigationCallback;

/**
 * FerrisNav 外部 API 主接口。
 *
 * 外部应用通过 bindService + AIDL 调用 FerrisNav 的导航能力。
 * 对应 OsmAnd 的 IOsmAndAidlInterface。
 */
interface IFerrisNavAidl {

    // ---- 导航控制 ----

    /**
     * 启动导航到指定坐标
     * @param obfPath OBF 文件路径
     * @param toLat 目的地纬度
     * @param toLon 目的地经度
     * @return 0=成功 1=失败
     */
    int startNavigation(String obfPath, double toLat, double toLon);

    /**
     * 停止当前导航
     * @return 0=成功
     */
    int stopNavigation();

    /**
     * 当前是否正在导航
     */
    boolean isNavigating();

    // ---- 搜索 ----

    /**
     * 搜索 POI/地址
     * @param query 搜索文本
     * @param limit 返回数量上限
     * @return JSON 数组字符串
     */
    String search(String query, int limit);

    // ---- 状态 ----

    /**
     * 获取当前导航状态 JSON
     */
    String getStateJson();

    /**
     * 取下一条播报文案
     * @return 文本，无播报返回 null
     */
    String pollVoice();

    // ---- 回调注册 ----

    /**
     * 注册导航状态回调（实时推送）
     */
    void registerNavigationCallback(INavigationCallback callback);

    /**
     * 注销导航状态回调
     */
    void unregisterNavigationCallback(INavigationCallback callback);
}